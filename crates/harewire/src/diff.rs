//! What changed between two texts, line by line, for showing to a person.

/// `' '` kept, `'-'` gone, `'+'` new, `'@'` lines left out.
pub type Line<'a> = (char, &'a str);

/// The changed lines with `around` lines before and after each change.
pub fn diff<'a>(old: &'a str, new: &'a str, around: usize) -> Vec<Line<'a>> {
    let (a, b): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (mid_a, mid_b) = (&a[start..a.len() - end], &b[start..b.len() - end]);

    let mut all: Vec<Line> = a[..start].iter().map(|l| (' ', *l)).collect();
    if mid_a.len() * mid_b.len() > 4_000_000 {
        // Too much to line up. All out, all in is still true.
        all.extend(mid_a.iter().map(|l| ('-', *l)));
        all.extend(mid_b.iter().map(|l| ('+', *l)));
    } else {
        // Longest common lines, the plain way.
        let (n, m) = (mid_a.len(), mid_b.len());
        let mut best = vec![0u32; (n + 1) * (m + 1)];
        let at = |i: usize, j: usize| i * (m + 1) + j;
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                best[at(i, j)] = match mid_a[i] == mid_b[j] {
                    true => best[at(i + 1, j + 1)] + 1,
                    false => best[at(i + 1, j)].max(best[at(i, j + 1)]),
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && mid_a[i] == mid_b[j] {
                all.push((' ', mid_a[i]));
                (i, j) = (i + 1, j + 1);
            } else if i < n && (j == m || best[at(i + 1, j)] >= best[at(i, j + 1)]) {
                all.push(('-', mid_a[i]));
                i += 1;
            } else {
                all.push(('+', mid_b[j]));
                j += 1;
            }
        }
    }
    all.extend(a[a.len() - end..].iter().map(|l| (' ', *l)));

    let mut show = vec![false; all.len()];
    for (i, _) in all.iter().enumerate().filter(|(_, (c, _))| *c != ' ') {
        show[i.saturating_sub(around)..(i + around + 1).min(all.len())].fill(true);
    }
    let mut out: Vec<Line> = vec![];
    for (i, line) in all.into_iter().enumerate() {
        match (show[i], out.last()) {
            (true, _) => out.push(line),
            (false, Some(('@', _))) => {}
            (false, _) => out.push(('@', "")),
        }
    }
    if out.iter().all(|(c, _)| *c == '@') { vec![] } else { out }
}

/// (lines added, lines removed)
pub fn count(lines: &[Line]) -> (usize, usize) {
    let of = |c| lines.iter().filter(|(k, _)| *k == c).count();
    (of('+'), of('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_what_changed_and_a_little_around_it() {
        let old = "a\nb\nc\nd\ne\nf\ng\n";
        let new = "a\nb\nc\nX\ne\nf\ng\nh\n";
        let d = diff(old, new, 1);
        let text: Vec<_> = d.iter().map(|(c, l)| format!("{c}{l}")).collect();
        assert_eq!(text, ["@", " c", "-d", "+X", " e", "@", " g", "+h"]);
        assert_eq!(count(&d), (2, 1));
        assert_eq!(diff("same\n", "same\n", 3), []);
        assert_eq!(count(&diff("", "a\nb\n", 3)), (2, 0));
        assert_eq!(count(&diff("a\nb\n", "", 3)), (0, 2));
    }
}
