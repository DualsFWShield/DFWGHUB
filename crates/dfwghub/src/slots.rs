//! Table canonique des 11 boutons physiques de la G502 X PLUS (et des souris
//! Logitech équipées de l'espion 0x8110) pour le remap « contrôle total ».
//!
//! Principe hybride (mode hôte + mappage 0x8110 + espion) :
//!   - un emplacement laissé en « défaut natif » dont l'action est un bouton
//!     souris standard garde son **canal HID direct** (1 = clic gauche,
//!     2 = clic droit, 3 = clic molette, 4 = X1, 5 = X2) : Windows et les jeux
//!     reçoivent l'entrée matérielle telle quelle, sans hook ni réinjection ;
//!   - tout emplacement remappé (touche, macro, désactivé…) est mis **muet**
//!     (canal 0) : l'espion 0x8110 signale son appui au moteur, qui exécute
//!     la liaison, et rien n'atteint Windows en parallèle ;
//!   - les emplacements sans bouton HID standard (pavé G / DPI Shift,
//!     inclinaisons, G9, G8, G7) passent aussi par l'espion, y compris en
//!     « défaut », pour que le moteur rejoue leur action native.
//!
//! L'espion est une simple écoute : il signale tous les emplacements tenus
//! (bit S-1 = emplacement S), même ceux laissés en entrée directe ; le moteur
//! ne traite que les bits de son masque de plan.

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

/// Nombre d'emplacements de la table (G502 X PLUS).
pub const SLOT_COUNT: u8 = 11;

/// Mappage usine des emplacements : chaque emplacement émet son numéro de bouton HID.
pub const DEFAULT_MAPPING: [u8; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// Canal HID « muet » du mappage 0x8110 : en mode hôte, l'emplacement n'émet
/// plus aucun rapport HID standard (Windows et les jeux ne le voient pas),
/// mais l'espion 0x8110 continue de signaler ses appuis au moteur.
pub const MUTE_CHANNEL: u8 = 0;

/// Canal HID direct d'un emplacement dont l'action native est un bouton
/// souris standard : laissé en « défaut », il est transmis tel quel à Windows
/// et aux jeux (aucun hook, aucune réinjection).
///   1 clic gauche → 1, 2 clic droit → 2, 3 clic molette → 3,
///   4 palette arrière (G4) → 4 (X1), 6 palette avant (G5) → 5 (X2).
/// Les emplacements 5 (pavé G / DPI Shift), 7-8 (inclinaisons) et 9-11
/// (G9/G8/G7) n'ont pas de bouton HID standard équivalent : ils restent
/// pilotés par DFWGHub via l'espion, même en « défaut ».
pub fn direct_channel(slot: u8) -> Option<u8> {
    match slot {
        1 => Some(1),
        2 => Some(2),
        3 => Some(3),
        4 => Some(4),
        6 => Some(5),
        _ => None,
    }
}

/// CID logique d'un emplacement (0 si l'emplacement est hors plage).
pub fn slot_cid(slot: u8) -> u16 {
    BUTTON_SLOTS
        .iter()
        .find(|entry| entry.slot == slot)
        .map(|entry| entry.cid)
        .unwrap_or(0)
}

/// Construit le plan de mappage 0x8110 pour une configuration de boutons :
/// renvoie le mappage par emplacement (canal direct ou muet) et le masque des
/// emplacements dont les appuis sont traités par le moteur.
/// `passthrough(slot)` est vrai quand l'emplacement garde son comportement
/// « défaut natif ».
pub fn plan(passthrough: impl Fn(u8) -> bool) -> ([u8; 11], u16) {
    let mut mapping = [MUTE_CHANNEL; 11];
    let mut engine_mask = 0u16;
    for slot in 1..=SLOT_COUNT {
        if passthrough(slot) {
            if let Some(channel) = direct_channel(slot) {
                mapping[usize::from(slot - 1)] = channel;
                continue;
            }
        }
        engine_mask |= logi_hid::spy_slot_bit(slot).unwrap_or(0);
    }
    (mapping, engine_mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_channels_are_distinct_and_standard() {
        // Clics et palettes non remappés : canaux HID standard 1 à 5, sans collision.
        let direct: Vec<(u8, u8)> = (1..=SLOT_COUNT)
            .filter_map(|slot| direct_channel(slot).map(|channel| (slot, channel)))
            .collect();
        assert_eq!(direct, vec![(1, 1), (2, 2), (3, 3), (4, 4), (6, 5)]);
        // Pavé G, inclinaisons et G9/G8/G7 : pas de canal HID direct.
        for slot in [5, 7, 8, 9, 10, 11] {
            assert_eq!(direct_channel(slot), None, "emplacement {slot}");
        }
        // Le canal 0 est réservé au mode muet ; aucun canal direct ne l'utilise.
        assert!(direct.iter().all(|(_, channel)| *channel != MUTE_CHANNEL));
    }

    #[test]
    fn plan_all_default_keeps_mouse_buttons_direct() {
        let (mapping, mask) = plan(|_| true);
        assert_eq!(mapping, [1, 2, 3, 4, 0, 5, 0, 0, 0, 0, 0]);
        // Seuls les emplacements sans bouton HID standard sont suivis par le moteur.
        let expected: u16 = [5, 7, 8, 9, 10, 11]
            .iter()
            .map(|slot| logi_hid::spy_slot_bit(*slot).unwrap())
            .fold(0, |acc, bit| acc | bit);
        assert_eq!(mask, expected);
        assert_eq!(mask, 0x07D0);
        // Les emplacements directs (1,2,3,4,6) ne sont jamais traités par le moteur.
        for slot in [1, 2, 3, 4, 6] {
            assert_eq!(mask & logi_hid::spy_slot_bit(slot).unwrap(), 0, "emplacement {slot}");
        }
    }

    #[test]
    fn plan_remapped_slots_are_muted_and_followed() {
        // Tous les emplacements remappés sauf le clic droit et la palette arrière.
        let (mapping, mask) = plan(|slot| matches!(slot, 2 | 4));
        assert_eq!(mapping, [0, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(mask, 0x07FF ^ 0x0002 ^ 0x0008);
        // Aucun emplacement remappé ne laisse de canal HID actif.
        for slot in [1, 3, 5, 6, 7, 8, 9, 10, 11] {
            assert_eq!(mapping[usize::from(slot - 1)], MUTE_CHANNEL, "emplacement {slot}");
            assert_ne!(mask & logi_hid::spy_slot_bit(slot).unwrap(), 0, "emplacement {slot}");
        }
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
        // Les CID historiques restent associés aux mêmes boutons physiques.
        assert_eq!(slot_cid(3), 0x0052);
        assert_eq!(slot_cid(4), 0x0053);
        assert_eq!(slot_cid(6), 0x0056);
    }
}
