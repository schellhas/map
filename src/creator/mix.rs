//! A set of shares that always add up to 100 %: the sliders of the zones, and of how many
//! junctions have how many roads. Moving one share moves the others, in proportion to what they
//! have, so that the total stays 100.

/// The total, in percent.
pub const TOTAL: u32 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mix {
    shares: Vec<u32>,
}

impl Mix {
    /// A mix with the given shares; they are brought to a total of 100 in proportion.
    pub fn new(shares: &[u32]) -> Self {
        assert!(!shares.is_empty(), "a mix needs at least one share");
        Self { shares: scale_to_total(&shares.iter().map(|&s| s as f64).collect::<Vec<_>>()) }
    }

    /// All shares equal (as far as 100 allows).
    pub fn even(count: usize) -> Self {
        Self::new(&vec![1; count])
    }

    pub fn len(&self) -> usize {
        self.shares.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shares.is_empty()
    }

    pub fn share(&self, index: usize) -> u32 {
        self.shares[index]
    }

    pub fn shares(&self) -> &[u32] {
        &self.shares
    }

    /// Sets one share (at most 100); the others give or take what is needed to keep the total.
    pub fn set(&mut self, index: usize, percent: u32) {
        let percent = percent.min(TOTAL);
        let others: Vec<f64> = self.shares.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, &s)| s as f64).collect();
        if others.is_empty() {
            return; // a single share is always 100
        }
        let rest = TOTAL - percent;
        // The others keep their proportions; if they are all zero they share equally.
        let weights = if others.iter().sum::<f64>() > 0.0 { others } else { vec![1.0; others.len()] };
        let scaled = scale_to(&weights, rest);
        let mut it = scaled.into_iter();
        for (i, share) in self.shares.iter_mut().enumerate() {
            *share = if i == index { percent } else { it.next().expect("one value per other share") };
        }
    }

    /// The shares as fractions of 1.
    pub fn fractions(&self) -> Vec<f32> {
        self.shares.iter().map(|&s| s as f32 / TOTAL as f32).collect()
    }
}

fn scale_to_total(weights: &[f64]) -> Vec<u32> {
    scale_to(weights, TOTAL)
}

/// Whole numbers in the proportions of `weights` that add up to exactly `total` (largest
/// remainder method). All-zero weights give an even split.
fn scale_to(weights: &[f64], total: u32) -> Vec<u32> {
    let sum: f64 = weights.iter().sum();
    let weights: Vec<f64> = if sum > 0.0 { weights.to_vec() } else { vec![1.0; weights.len()] };
    let sum: f64 = weights.iter().sum();
    let exact: Vec<f64> = weights.iter().map(|w| w / sum * f64::from(total)).collect();
    let mut floors: Vec<u32> = exact.iter().map(|e| e.floor() as u32).collect();
    let mut missing = total - floors.iter().sum::<u32>();
    let mut by_remainder: Vec<usize> = (0..exact.len()).collect();
    by_remainder.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())).then(a.cmp(&b)));
    for &i in by_remainder.iter().cycle() {
        if missing == 0 {
            break;
        }
        floors[i] += 1;
        missing -= 1;
    }
    floors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_mix_adds_up_to_one_hundred_in_the_proportions_given() {
        assert_eq!(Mix::new(&[1, 1, 2]).shares(), [25, 25, 50]);
        assert_eq!(Mix::new(&[10, 20, 30, 40]).shares(), [10, 20, 30, 40]);
        assert_eq!(Mix::new(&[0, 0, 0]).shares().iter().sum::<u32>(), 100, "all zero: an even split");
        assert_eq!(Mix::even(3).shares().iter().sum::<u32>(), 100);
        assert_eq!(Mix::even(1).shares(), [100]);
    }

    #[test]
    fn setting_a_share_moves_the_others_in_proportion() {
        let mut mix = Mix::new(&[40, 40, 20]);
        mix.set(0, 60);
        assert_eq!(mix.shares(), [60, 27, 13]);
        assert_eq!(mix.share(0), 60);
        assert_eq!(mix.len(), 3);
    }

    #[test]
    fn the_total_is_always_one_hundred_whatever_is_done() {
        let mut mix = Mix::new(&[5, 20, 40, 25, 8, 2]);
        for step in 0..500u32 {
            mix.set((step as usize * 7) % mix.len(), (step * 37) % 130);
            assert_eq!(mix.shares().iter().sum::<u32>(), 100, "after step {step}: {:?}", mix.shares());
        }
    }

    #[test]
    fn one_share_can_take_everything_and_the_others_can_come_back() {
        let mut mix = Mix::new(&[50, 30, 20]);
        mix.set(1, 100);
        assert_eq!(mix.shares(), [0, 100, 0]);
        mix.set(0, 40);
        assert_eq!(mix.shares(), [40, 60, 0], "the one that had everything gives up what is needed");
        mix.set(2, 0);
        assert_eq!(mix.shares(), [40, 60, 0]);
    }

    #[test]
    fn a_share_beyond_one_hundred_is_cut_to_one_hundred() {
        let mut mix = Mix::new(&[50, 50]);
        mix.set(0, 250);
        assert_eq!(mix.shares(), [100, 0]);
    }

    #[test]
    fn the_others_share_equally_when_they_had_nothing() {
        let mut mix = Mix::new(&[100, 0, 0]);
        mix.set(0, 40);
        assert_eq!(mix.shares(), [40, 30, 30]);
    }

    #[test]
    fn a_single_share_stays_one_hundred() {
        let mut mix = Mix::even(1);
        mix.set(0, 30);
        assert_eq!(mix.shares(), [100]);
    }

    #[test]
    fn fractions_add_up_to_one() {
        let fractions = Mix::new(&[5, 20, 40, 25, 8, 2]).fractions();
        assert!((fractions.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!(!Mix::even(2).is_empty());
    }
}
