//! Table canonique des 11 boutons physiques de la G502 X PLUS (et des souris
//! Logitech équipées de l'espion 0x8110) pour le remap « contrôle total ».
//!
//! En mode hôte avec un mappage personnalisé (0x8110 fn 4) :
//!   - emplacements 1 à 8 → boutons HID 6 à 13 (ignorés par Windows, donc
//!     sans effet fantôme) ; l'espion 0x8110 signale leurs appuis (bit 9 à 16) ;
//!   - emplacement 9 (G9) → bouton HID 3 (clic molette) ;
//!   - emplacement 10 (G8) → bouton HID 4 (X1) ;
//!   - emplacement 11 (G7) → bouton HID 5 (X2).
//! Les canaux HID 3/4/5 sont interceptés par le hook souris Windows, qui les
//! traduit en événements d'emplacement pour le moteur.

/// Un emplacement de bouton physique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonSlot {
    /// Numéro d'emplacement HID++ (1 à 11), aussi numéro de bouton par défaut.
    pub slot: u8,
    /// Identifiant logique utilisé comme clé des liaisons dans les profils.
    pub cid: u16,
    /// Nom court affiché dans l'interface.
    pub name: &'static str,
    /// Description de l'action native (remise à zéro du mappage usine).
    pub native: &'static str,
}

/// Les 11 boutons, dans l'ordre des emplacements 1 à 11.
pub const BUTTON_SLOTS: [ButtonSlot; 11] = [
    ButtonSlot { slot: 1, cid: 0x0050, name: "Clic gauche", native: "Clic gauche" },
    ButtonSlot { slot: 2, cid: 0x0051, name: "Clic droit", native: "Clic droit" },
    ButtonSlot { slot: 3, cid: 0x0052, name: "Clic molette", native: "Clic central (appui sur la molette)" },
    ButtonSlot { slot: 4, cid: 0x0053, name: "Palette arrière (G4)", native: "Bouton retour (X1)" },
    ButtonSlot { slot: 5, cid: 0x00C3, name: "Pavé G (repose-pouce)", native: "DPI Shift (maintenir)" },
    ButtonSlot { slot: 6, cid: 0x0056, name: "Palette avant (G5)", native: "Bouton avancer (X2)" },
    ButtonSlot { slot: 7, cid: 0x005B, name: "Inclinaison gauche", native: "Défilement latéral vers la gauche" },
    ButtonSlot { slot: 8, cid: 0x005D, name: "Inclinaison droite", native: "Défilement latéral vers la droite" },
    ButtonSlot { slot: 9, cid: 0x00C4, name: "G9 (sous la molette)", native: "Profil suivant" },
    ButtonSlot { slot: 10, cid: 0x00C5, name: "G8 (haut, près du clic gauche)", native: "Palier DPI suivant" },
    ButtonSlot { slot: 11, cid: 0x00C6, name: "G7 (bas, près du clic gauche)", native: "Palier DPI précédent" },
];

/// Emplacement correspondant à un CID logique (None si le CID n'est pas dans la table).
pub fn slot_for_cid(cid: u16) -> Option<u8> {
    BUTTON_SLOTS
        .iter()
        .find(|entry| entry.cid == cid)
        .map(|entry| entry.slot)
}

/// Mappage usine des emplacements : chaque emplacement émet son numéro de bouton HID.
pub const DEFAULT_MAPPING: [u8; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// Mappage utilisé pendant le remap : emplacements 1..8 muets côté Windows
/// (boutons HID 6..13), emplacements 9, 10, 11 sur les canaux du hook
/// (HID 3 = clic molette, HID 4 = X1, HID 5 = X2).
pub const REMAP_MAPPING: [u8; 11] = [6, 7, 8, 9, 10, 11, 12, 13, 3, 4, 5];

/// CID logique d'un emplacement (0 si l'emplacement est hors plage).
pub fn slot_cid(slot: u8) -> u16 {
    BUTTON_SLOTS
        .iter()
        .find(|entry| entry.slot == slot)
        .map(|entry| entry.cid)
        .unwrap_or(0)
}

/// Emplacement associé à un bouton HID du canal du hook (3, 4 ou 5), ou None.
/// 3 (clic molette) → G9 (emplacement 9), 4 (X1) → G8 (10), 5 (X2) → G7 (11).
pub fn hid_button_slot(hid_button: u16) -> Option<u8> {
    match hid_button {
        3 => Some(BUTTON_SLOTS[8].slot),
        4 => Some(BUTTON_SLOTS[9].slot),
        5 => Some(BUTTON_SLOTS[10].slot),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_routes_first_eight_slots_through_silent_hid_buttons() {
        for index in 0..8 {
            assert!((6..=13).contains(&REMAP_MAPPING[index]), "emplacement {} doit être muet", index + 1);
            assert_eq!(hid_button_slot(REMAP_MAPPING[index] as u16), None);
        }
        // Les trois derniers emplacements passent par les canaux du hook.
        for index in 8..11 {
            let channel = REMAP_MAPPING[index] as u16;
            assert!(matches!(channel, 3..=5));
            assert_eq!(hid_button_slot(channel), Some(BUTTON_SLOTS[index].slot));
        }
        // Aucun canal du hook n'est utilisé par deux emplacements.
        let mut channels: Vec<u8> = REMAP_MAPPING[8..].to_vec();
        channels.sort_unstable();
        channels.dedup();
        assert_eq!(channels.len(), 3);
    }

    #[test]
    fn cids_are_unique_and_round_trip() {
        for entry in BUTTON_SLOTS {
            assert_eq!(slot_cid(entry.slot), entry.cid);
            assert_eq!(slot_for_cid(entry.cid), Some(entry.slot));
            assert_eq!(BUTTON_SLOTS[entry.slot as usize - 1].slot, entry.slot);
        }
        assert_eq!(slot_for_cid(0x00CD), None);
        let mut cids: Vec<u16> = BUTTON_SLOTS.iter().map(|entry| entry.cid).collect();
        cids.sort_unstable();
        cids.dedup();
        assert_eq!(cids.len(), 11);
        assert_eq!(slot_cid(0), 0);
        assert_eq!(slot_cid(12), 0);
        // Les CID historiques du hook restent associés aux mêmes boutons physiques.
        assert_eq!(slot_cid(3), 0x0052);
        assert_eq!(slot_cid(4), 0x0053);
        assert_eq!(slot_cid(6), 0x0056);
    }
}
