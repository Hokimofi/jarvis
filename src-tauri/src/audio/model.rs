//! Tipos puros do inventário de áudio (sem chamadas ao Windows).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flow {
    Render,
    Capture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EndpointState {
    Active,
    Disabled,
    NotPresent,
    Unplugged,
}

impl EndpointState {
    /// Converte `DEVICE_STATE_*` do MMDevice.
    pub fn from_raw(v: u32) -> Self {
        match v {
            1 => Self::Active,
            2 => Self::Disabled,
            8 => Self::Unplugged,
            _ => Self::NotPresent,
        }
    }
}

/// Barramento/perfil, deduzido do nome do enumerador do dispositivo (PKEY_Device_EnumeratorName).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Bus {
    /// Bluetooth clássico em perfil de música (A2DP).
    BluetoothStereo,
    /// Bluetooth em perfil de chamada (HFP/HSP): microfone liberado, qualidade de telefone.
    BluetoothHandsFree,
    BluetoothLe,
    Usb,
    /// Placa de som da placa-mãe (P2), HDMI da placa de vídeo etc.
    Internal,
    /// Drivers de software (Steam Streaming, cabos virtuais).
    Virtual,
    Unknown,
}

impl Bus {
    pub fn from_enumerator(name: &str) -> Bus {
        match name.trim().to_ascii_uppercase().as_str() {
            "BTHENUM" => Bus::BluetoothStereo,
            "BTHHFENUM" => Bus::BluetoothHandsFree,
            "BTHLEDEVICE" | "BTHLE" => Bus::BluetoothLe,
            "USB" => Bus::Usb,
            "HDAUDIO" | "PCI" | "INTELAUDIO" | "ACPI" | "SST" => Bus::Internal,
            "ROOT" | "SWD" | "SW" => Bus::Virtual,
            _ => Bus::Unknown,
        }
    }

    pub fn is_bluetooth(self) -> bool {
        matches!(self, Bus::BluetoothStereo | Bus::BluetoothHandsFree | Bus::BluetoothLe)
    }
}

/// `EndpointFormFactor` do Core Audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FormFactor {
    RemoteNetwork,
    Speakers,
    LineLevel,
    Headphones,
    Microphone,
    Headset,
    Handset,
    DigitalPassthrough,
    Spdif,
    DigitalDisplay,
    Unknown,
}

impl FormFactor {
    pub fn from_raw(v: u32) -> Self {
        use FormFactor::*;
        match v {
            0 => RemoteNetwork,
            1 => Speakers,
            2 => LineLevel,
            3 => Headphones,
            4 => Microphone,
            5 => Headset,
            6 => Handset,
            7 => DigitalPassthrough,
            8 => Spdif,
            9 => DigitalDisplay,
            _ => Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    /// ID persistente do MMDevice (`{0.0.0.00000000}.{guid}`).
    pub id: String,
    /// Nome completo exibido pelo Windows, ex.: "Fones de ouvido (JBL Tune 510BT)".
    pub name: String,
    /// Nome do aparelho/adaptador, ex.: "JBL Tune 510BT".
    pub device: String,
    pub flow: Flow,
    pub state: EndpointState,
    pub bus: Bus,
    pub form: FormFactor,
    /// Agrupa endpoints do mesmo aparelho físico (estéreo + viva-voz de um fone Bluetooth).
    pub container: Option<String>,
    pub default_console: bool,
    pub default_comms: bool,
}

impl Endpoint {
    pub fn is_active(&self) -> bool {
        self.state == EndpointState::Active
    }

    /// Presente no sistema (ativo, ou pareado/plugável mas desconectado).
    pub fn is_usable(&self) -> bool {
        matches!(self.state, EndpointState::Active | EndpointState::Unplugged)
    }

    pub fn is_headphones_like(&self) -> bool {
        matches!(self.form, FormFactor::Headphones | FormFactor::Headset | FormFactor::Handset)
    }

    pub fn is_speaker_like(&self) -> bool {
        matches!(self.form, FormFactor::Speakers | FormFactor::LineLevel | FormFactor::DigitalDisplay)
    }

    /// Tipo em pt-BR. Fone com fio nunca é rotulado como Bluetooth.
    pub fn kind_label(&self) -> &'static str {
        match self.bus {
            Bus::BluetoothStereo => return "Bluetooth (estéreo)",
            Bus::BluetoothHandsFree => return "Bluetooth (viva-voz)",
            Bus::BluetoothLe => return "Bluetooth LE",
            Bus::Virtual => return "Virtual",
            _ => {}
        }
        let usb = self.bus == Bus::Usb;
        match (self.flow, self.form) {
            (_, FormFactor::DigitalDisplay) => "HDMI / monitor",
            (_, FormFactor::Headset) => "Headset",
            (Flow::Render, FormFactor::Headphones) if usb => "Fone USB",
            (Flow::Render, FormFactor::Headphones) => "Fone com fio",
            (Flow::Render, FormFactor::Speakers) => "Caixa de som / alto-falantes",
            (Flow::Render, FormFactor::Spdif) => "Saída digital",
            (Flow::Render, FormFactor::LineLevel) => "Saída de linha",
            (Flow::Capture, _) if usb => "Microfone USB",
            (Flow::Capture, _) => "Microfone",
            (Flow::Render, _) if usb => "Saída USB",
            (Flow::Render, _) => "Saída de áudio",
        }
    }

    pub fn state_label(&self) -> &'static str {
        match self.state {
            EndpointState::Active => "Disponível",
            EndpointState::Unplugged if self.bus.is_bluetooth() => "Pareado, desconectado",
            EndpointState::Unplugged => "Desconectado",
            EndpointState::Disabled => "Desativado",
            EndpointState::NotPresent => "Ausente",
        }
    }

    /// Nome para mensagens. Aparelhos Bluetooth/USB têm nome próprio ("JBL Tune 510BT");
    /// placas de som e drivers virtuais repetem o adaptador em várias saídas, então vale o nome completo
    /// ("Headphones (High Definition Audio Device)").
    pub fn short_name(&self) -> &str {
        let own = self.bus.is_bluetooth() || self.bus == Bus::Usb;
        if own && !self.device.trim().is_empty() { &self.device } else { &self.name }
    }

    /// Conector físico sem nada plugado (P2/HDMI vazio): não é um aparelho a oferecer.
    pub fn is_empty_jack(&self) -> bool {
        self.state == EndpointState::Unplugged && !self.bus.is_bluetooth()
    }
}

/// Caixa de som tocando com um microfone que não é de headset: o som volta pelo microfone.
pub fn echo_risk(output: &Endpoint, input: &Endpoint) -> bool {
    if output.bus == Bus::Virtual || input.bus == Bus::Virtual {
        return false;
    }
    if !output.is_speaker_like() && output.bus != Bus::BluetoothHandsFree {
        return false;
    }
    let same_device = output.container.is_some() && output.container == input.container;
    !(input.form == FormFactor::Headset || same_device && input.bus == Bus::BluetoothHandsFree)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn ep(id: &str, name: &str, flow: Flow, bus: Bus, form: FormFactor, state: EndpointState) -> Endpoint {
        Endpoint {
            id: id.into(),
            name: name.into(),
            device: name.into(),
            flow,
            state,
            bus,
            form,
            container: None,
            default_console: false,
            default_comms: false,
        }
    }

    #[test]
    fn barramento_pelo_enumerador() {
        assert_eq!(Bus::from_enumerator("BTHENUM"), Bus::BluetoothStereo);
        assert_eq!(Bus::from_enumerator("bthhfenum"), Bus::BluetoothHandsFree);
        assert_eq!(Bus::from_enumerator("HDAUDIO"), Bus::Internal);
        assert_eq!(Bus::from_enumerator("USB"), Bus::Usb);
        assert_eq!(Bus::from_enumerator("ROOT"), Bus::Virtual);
        assert_eq!(Bus::from_enumerator("XYZ"), Bus::Unknown);
    }

    #[test]
    fn rotulos_distinguem_fone_com_fio_de_bluetooth() {
        let p2 = ep("a", "Headphones", Flow::Render, Bus::Internal, FormFactor::Headphones, EndpointState::Active);
        assert_eq!(p2.kind_label(), "Fone com fio");
        let bt = ep("b", "JBL", Flow::Render, Bus::BluetoothStereo, FormFactor::Headphones, EndpointState::Unplugged);
        assert_eq!(bt.kind_label(), "Bluetooth (estéreo)");
        assert_eq!(bt.state_label(), "Pareado, desconectado");
        let hf = ep("c", "JBL", Flow::Capture, Bus::BluetoothHandsFree, FormFactor::Headset, EndpointState::Active);
        assert_eq!(hf.kind_label(), "Bluetooth (viva-voz)");
        let usb = ep("d", "C922", Flow::Capture, Bus::Usb, FormFactor::Microphone, EndpointState::Active);
        assert_eq!(usb.kind_label(), "Microfone USB");
        let hdmi = ep("e", "LG", Flow::Render, Bus::Internal, FormFactor::DigitalDisplay, EndpointState::Active);
        assert_eq!(hdmi.kind_label(), "HDMI / monitor");
    }

    #[test]
    fn estados_brutos() {
        assert_eq!(EndpointState::from_raw(1), EndpointState::Active);
        assert_eq!(EndpointState::from_raw(8), EndpointState::Unplugged);
        assert_eq!(FormFactor::from_raw(3), FormFactor::Headphones);
        assert_eq!(FormFactor::from_raw(99), FormFactor::Unknown);
    }

    #[test]
    fn risco_de_eco() {
        let caixa = ep("s", "Caixa", Flow::Render, Bus::Internal, FormFactor::Speakers, EndpointState::Active);
        let fone = ep("h", "Fone", Flow::Render, Bus::Internal, FormFactor::Headphones, EndpointState::Active);
        let mic_pc = ep("m", "Mic", Flow::Capture, Bus::Usb, FormFactor::Microphone, EndpointState::Active);
        let headset = ep("hs", "Headset", Flow::Capture, Bus::Usb, FormFactor::Headset, EndpointState::Active);
        assert!(echo_risk(&caixa, &mic_pc));
        assert!(!echo_risk(&caixa, &headset));
        assert!(!echo_risk(&fone, &mic_pc));
        let mut vv_out = ep("v1", "JBL", Flow::Render, Bus::BluetoothHandsFree, FormFactor::Speakers, EndpointState::Active);
        let mut vv_in = ep("v2", "JBL", Flow::Capture, Bus::BluetoothHandsFree, FormFactor::Microphone, EndpointState::Active);
        vv_out.container = Some("c1".into());
        vv_in.container = Some("c1".into());
        assert!(!echo_risk(&vv_out, &vv_in), "viva-voz do próprio aparelho cancela eco");
        assert!(echo_risk(&vv_out, &mic_pc));
        let steam = ep("st", "Steam", Flow::Render, Bus::Virtual, FormFactor::Speakers, EndpointState::Active);
        assert!(!echo_risk(&steam, &mic_pc), "saída virtual não toca no ambiente");
    }

    #[test]
    fn nomes_para_mensagens() {
        let mut p2 = ep("a", "Headphones (High Definition Audio Device)", Flow::Render, Bus::Internal, FormFactor::Headphones, EndpointState::Active);
        p2.device = "High Definition Audio Device".into();
        assert_eq!(p2.short_name(), "Headphones (High Definition Audio Device)");
        let mut bt = ep("b", "Fones de ouvido (JBL Tune)", Flow::Render, Bus::BluetoothStereo, FormFactor::Headphones, EndpointState::Unplugged);
        bt.device = "JBL Tune".into();
        assert_eq!(bt.short_name(), "JBL Tune");
        assert!(!bt.is_empty_jack());
        let hdmi = ep("h", "NVIDIA Output", Flow::Render, Bus::Internal, FormFactor::DigitalDisplay, EndpointState::Unplugged);
        assert!(hdmi.is_empty_jack());
    }
}
