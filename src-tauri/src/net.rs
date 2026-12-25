//! パソコンのネットワークの状態（アダプタ・既定ゲートウェイ・その MAC アドレス）
//! 読むだけ。管理者権限は要らない。
use crate::model::Adapter;
use crate::win::{json_array, powershell};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Snapshot {
    pub adapters: Vec<Adapter>,
    /// 既定の経路に使われているアダプタの名前
    pub primary: Option<String>,
    pub gateway_mac: Option<String>,
}

impl Snapshot {
    pub fn primary_adapter(&self) -> Option<&Adapter> {
        let p = self.primary.as_deref();
        self.adapters
            .iter()
            .find(|a| Some(a.name.as_str()) == p)
            .or_else(|| self.adapters.iter().find(|a| a.up && a.gateway.is_some()))
    }
    pub fn gateway(&self) -> Option<String> {
        self.primary_adapter().and_then(|a| a.gateway.clone())
    }
}

const SCRIPT: &str = r#"
$out = @()
$best = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue |
  Sort-Object { $_.RouteMetric + [int](Get-NetIPInterface -InterfaceIndex $_.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue).InterfaceMetric } |
  Select-Object -First 1
foreach ($a in @(Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object { $_.HardwareInterface })) {
  $i = $a.ifIndex
  $c = Get-NetIPConfiguration -InterfaceIndex $i -ErrorAction SilentlyContinue
  $v4 = Get-NetIPAddress -InterfaceIndex $i -AddressFamily IPv4 -ErrorAction SilentlyContinue | Select-Object -First 1
  $v6 = @(Get-NetIPAddress -InterfaceIndex $i -AddressFamily IPv6 -ErrorAction SilentlyContinue |
    Where-Object { $_.IPAddress -notmatch '^(fe80|fd|fc)' -and $_.IPAddress -ne '::1' } | ForEach-Object { $_.IPAddress })
  $ipif = Get-NetIPInterface -InterfaceIndex $i -AddressFamily IPv4 -ErrorAction SilentlyContinue
  $w = Get-CimInstance Win32_NetworkAdapterConfiguration -Filter "InterfaceIndex=$i" -ErrorAction SilentlyContinue
  $kind = if ($a.PhysicalMediaType -match '802\.11' -or $a.NdisPhysicalMedium -eq 9) { 'wifi' } elseif ($a.PhysicalMediaType -match '802\.3') { 'ethernet' } else { 'other' }
  $out += [pscustomobject]@{
    name = $a.Name; description = $a.InterfaceDescription; kind = $kind; up = ($a.Status -eq 'Up')
    mac = ($a.MacAddress -replace '-', ':'); ipv4 = $v4.IPAddress; prefix = $v4.PrefixLength
    gateway = ($c.IPv4DefaultGateway | Select-Object -First 1).NextHop
    dns = @($c.DNSServer | Where-Object { $_.AddressFamily -eq 2 } | ForEach-Object { $_.ServerAddresses })
    dhcp = ($ipif.Dhcp -eq 'Enabled'); dhcpServer = $w.DHCPServer
    ipv6Global = $v6; ipv6Gateway = ($c.IPv6DefaultGateway | Select-Object -First 1).NextHop
    isPrimary = ($best -and $best.ifIndex -eq $i)
  }
}
$gwMac = $null
$p = $out | Where-Object { $_.isPrimary } | Select-Object -First 1
if ($p -and $p.gateway) {
  $n = Get-NetNeighbor -IPAddress $p.gateway -ErrorAction SilentlyContinue | Where-Object { $_.LinkLayerAddress -and $_.LinkLayerAddress -ne '00-00-00-00-00-00' } | Select-Object -First 1
  if ($n) { $gwMac = ($n.LinkLayerAddress -replace '-', ':') }
}
[pscustomobject]@{ adapters = @($out); primary = $p.name; gatewayMac = $gwMac } | ConvertTo-Json -Depth 5 -Compress
"#;

pub fn snapshot() -> Result<Snapshot, String> {
    if crate::mock::enabled() {
        return crate::mock::client_snapshot();
    }
    let s = powershell(SCRIPT)?;
    parse(&s)
}

pub fn parse(s: &str) -> Result<Snapshot, String> {
    let v: serde_json::Value = serde_json::from_str(s.trim()).map_err(|e| format!("読み取りに失敗: {e}"))?;
    let adapters = json_array(&v["adapters"].to_string())
        .into_iter()
        .filter_map(|a| {
            let mut a = a;
            // PowerShell は空のとき null や単体の文字列を返すので、配列にそろえる
            for k in ["dns", "ipv6Global"] {
                a[k] = match a[k].take() {
                    serde_json::Value::Null => serde_json::json!([]),
                    serde_json::Value::String(s) => serde_json::json!([s]),
                    x => x,
                };
            }
            serde_json::from_value::<Adapter>(a).ok()
        })
        .collect();
    Ok(Snapshot {
        adapters,
        primary: v["primary"].as_str().map(String::from),
        gateway_mac: v["gatewayMac"].as_str().map(|s| s.to_ascii_uppercase()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_powershell_output() {
        let s = r#"{"adapters":{"name":"Wi-Fi","description":"Intel","kind":"wifi","up":true,"mac":"AA:BB:CC:DD:EE:FF","ipv4":"192.168.11.5","prefix":24,"gateway":"192.168.11.1","dns":"192.168.11.1","dhcp":true,"dhcpServer":"192.168.11.1","ipv6Global":null,"ipv6Gateway":null,"isPrimary":true},"primary":"Wi-Fi","gatewayMac":"4c:e6:76:00:00:01"}"#;
        let p = parse(s).unwrap();
        assert_eq!(p.adapters.len(), 1);
        assert_eq!(p.gateway().as_deref(), Some("192.168.11.1"));
        assert_eq!(p.adapters[0].dns, vec!["192.168.11.1"]);
        assert_eq!(p.gateway_mac.as_deref(), Some("4C:E6:76:00:00:01"));
    }

    /// 実機で読む（cargo test live_snapshot -- --ignored --nocapture）
    #[test]
    #[ignore]
    fn live_snapshot() {
        let s = powershell(SCRIPT).unwrap();
        println!("{s}");
        println!("{:#?}", parse(&s).unwrap());
    }
}
