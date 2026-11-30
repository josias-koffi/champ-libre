//! Budget des générations payantes : montants, plafonds (projet, mois) et journal des coûts.
//!
//! Les montants sont en dollars US, comptés en micro-dollars entiers (`Montant`) : aucun arrondi flottant ne
//! s'accumule dans le journal. Les prix des fournisseurs sont en dollars, comme sur leurs sites.

use serde::{Deserialize, Serialize};

/// Un montant en dollars US, en micro-dollars (1 $ = 1 000 000).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Montant(pub u64);

impl Montant {
    pub const ZERO: Montant = Montant(0);

    /// Depuis des dollars (`0.64` → 640 000), arrondi au micro-dollar le plus proche ; négatif ou non fini → 0.
    pub fn depuis_dollars(dollars: f64) -> Montant {
        if dollars.is_finite() && dollars > 0.0 {
            Montant((dollars * 1_000_000.0).round() as u64)
        } else {
            Montant::ZERO
        }
    }

    /// En dollars (pour l'affichage).
    pub fn dollars(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }

    pub fn saturating_add(self, autre: Montant) -> Montant {
        Montant(self.0.saturating_add(autre.0))
    }

    /// Affichage français : « 0,64 $ », « 12,30 $ », « 0,004 $ » sous un centime (trois décimales au plus).
    pub fn texte(self) -> String {
        let centimes = (self.0 + 5_000) / 10_000;
        if self.0 > 0 && self.0 < 10_000 {
            let milliemes = (self.0 + 500) / 1_000;
            return format!("0,{:03} $", milliemes.max(1));
        }
        format!("{},{:02} $", centimes / 100, centimes % 100)
    }
}
