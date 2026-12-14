//! Detecção e diagnóstico de dispositivos de áudio virtuais no Windows.
//!
//! Identifica automaticamente drivers como VB-Audio Virtual Cable, Voicemeeter,
//! Virtual Audio Cable, SteelSeries Sonar, Elgato Wave Link, entre outros,
//! sem interferir no microfone físico do usuário.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum VirtualDriverKind {
    VbAudioCable,
    Voicemeeter,
    VirtualAudioCable,
    ElgatoWaveLink,
    SteelSeriesSonar,
    OtherVirtual,
    Physical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualDeviceClassification {
    pub is_virtual: bool,
    pub kind: VirtualDriverKind,
    pub badge: String,
    pub obs_hint: String,
}

/// Classifica um dispositivo de saída pelo nome para identificar cabos virtuais.
pub fn classify_output_device(device_name: &str) -> VirtualDeviceClassification {
    let lower = device_name.to_lowercase();

    if lower.contains("cable input") || lower.contains("vb-audio virtual") {
        return VirtualDeviceClassification {
            is_virtual: true,
            kind: VirtualDriverKind::VbAudioCable,
            badge: "VB-Audio Virtual Cable".into(),
            obs_hint: "No OBS Studio, selecione 'CABLE Output (VB-Audio Virtual Cable)' como fonte de Captura de Entrada de Áudio.".into(),
        };
    }

    if lower.contains("voicemeeter") {
        return VirtualDeviceClassification {
            is_virtual: true,
            kind: VirtualDriverKind::Voicemeeter,
            badge: "Voicemeeter Virtual".into(),
            obs_hint: "No OBS Studio, selecione a saída correspondente do Voicemeeter (ex.: 'Voicemeeter Output') como microfone/entrada.".into(),
        };
    }

    if lower.contains("virtual audio cable") || lower.contains("line 1") && lower.contains("virtual") {
        return VirtualDeviceClassification {
            is_virtual: true,
            kind: VirtualDriverKind::VirtualAudioCable,
            badge: "Virtual Audio Cable".into(),
            obs_hint: "No OBS Studio, selecione a linha virtual correspondente na Captura de Entrada de Áudio.".into(),
        };
    }

    if lower.contains("wave link") || lower.contains("elgato") && lower.contains("sfx") {
        return VirtualDeviceClassification {
            is_virtual: true,
            kind: VirtualDriverKind::ElgatoWaveLink,
            badge: "Elgato Wave Link".into(),
            obs_hint: "No OBS Studio, utilize o canal Wave Link Stream Mix ou SFX.".into(),
        };
    }

    if lower.contains("sonar") && lower.contains("steelseries") {
        return VirtualDeviceClassification {
            is_virtual: true,
            kind: VirtualDriverKind::SteelSeriesSonar,
            badge: "SteelSeries Sonar".into(),
            obs_hint: "No OBS Studio, selecione 'SteelSeries Sonar - Microphone' ou o canal virtual configurado.".into(),
        };
    }

    if lower.contains("virtual") || lower.contains("vb-audio") || lower.contains("hi-fi cable") {
        return VirtualDeviceClassification {
            is_virtual: true,
            kind: VirtualDriverKind::OtherVirtual,
            badge: "Dispositivo Virtual".into(),
            obs_hint: "No OBS Studio, selecione a contraparte de gravação/entrada deste dispositivo virtual.".into(),
        };
    }

    VirtualDeviceClassification {
        is_virtual: false,
        kind: VirtualDriverKind::Physical,
        badge: "Saída Física".into(),
        obs_hint: "Recomendado apenas para Monitoramento (fones de ouvido).".into(),
    }
}

/// Passos estruturados exibidos na tela "Configuração para Live" (OBS / TikTok Live Studio).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObsSetupStep {
    pub step: u8,
    pub title: String,
    pub description: String,
    pub detail: String,
}

pub fn get_obs_setup_guide() -> Vec<ObsSetupStep> {
    vec![
        ObsSetupStep {
            step: 1,
            title: "Instale ou selecione um dispositivo virtual".into(),
            description: "Use o VB-Audio Virtual Cable (gratuito) ou Voicemeeter para criar um microfone virtual no Windows.".into(),
            detail: "Após instalar o VB-Audio Virtual Cable, reinicie o áudio ou o SoundDeck Studio para detectar 'CABLE Input (VB-Audio Virtual Cable)'.".into(),
        },
        ObsSetupStep {
            step: 2,
            title: "Configure a Saída 2 (Live) no SoundDeck".into(),
            description: "Em Dispositivos de Áudio, selecione o dispositivo virtual como Saída 2 (Live) e seus fones na Saída 1 (Monitoramento).".into(),
            detail: "Seu microfone físico não é alterado nem interrompido — ele continua funcionando normalmente no seu canal de voz.".into(),
        },
        ObsSetupStep {
            step: 3,
            title: "Abra o OBS Studio ou TikTok Live Studio".into(),
            description: "Acesse a cena da sua transmissão onde deseja incluir os efeitos sonoros.".into(),
            detail: "Mantenha seu microfone físico em sua própria fonte de áudio separada.".into(),
        },
        ObsSetupStep {
            step: 4,
            title: "Adicione uma fonte de Captura de Entrada de Áudio".into(),
            description: "No painel Fontes do OBS, clique em '+' → 'Captura de Entrada de Áudio' e nomeie como 'SoundDeck Efeitos'.".into(),
            detail: "No TikTok Live Studio, adicione uma nova fonte de Microfone/Áudio auxiliar.".into(),
        },
        ObsSetupStep {
            step: 5,
            title: "Selecione o dispositivo virtual (CABLE Output)".into(),
            description: "Nas propriedades da fonte criada, escolha 'CABLE Output (VB-Audio Virtual Cable)' ou a saída do Voicemeeter.".into(),
            detail: "Atenção: no SoundDeck você envia para 'CABLE Input' e no OBS você captura de 'CABLE Output'.".into(),
        },
        ObsSetupStep {
            step: 6,
            title: "Ajuste os níveis e teste o áudio".into(),
            description: "Clique em 'TESTAR ÁUDIO' abaixo e observe o medidor da Saída Live aqui e no Mixer do OBS Studio.".into(),
            detail: "Recomendamos deixar os efeitos entre -12 dB e -6 dB no OBS para não encobrir a sua voz.".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_virtual_device_detection() {
        let vb = classify_output_device("CABLE Input (VB-Audio Virtual Cable)");
        assert!(vb.is_virtual);
        assert_eq!(vb.kind, VirtualDriverKind::VbAudioCable);

        let vm = classify_output_device("VoiceMeeter Input (VB-Audio VoiceMeeter VAIO)");
        assert!(vm.is_virtual);
        assert_eq!(vm.kind, VirtualDriverKind::Voicemeeter);

        let real = classify_output_device("Fones de Ouvido (Realtek(R) Audio)");
        assert!(!real.is_virtual);
        assert_eq!(real.kind, VirtualDriverKind::Physical);
    }
}
