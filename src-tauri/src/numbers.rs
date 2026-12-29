//! Writes spoken Bosnian/Croatian numbers as digits: "pet miligrama" -> "5 mg".
//! Anything ambiguous stays in words, because a wrong number in a medical note
//! is worse than a spelled-out one.

/// What a number word adds, and whether it may follow the number built so far.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Unit,
    Teen,
    Ten,
    Hundred,
    Thousand,
}

fn number_word(word: &str) -> Option<(u32, Kind)> {
    use Kind::*;
    Some(match word {
        "nula" => (0, Unit),
        "jedan" | "jedna" | "jedno" | "jednu" | "jednog" => (1, Unit),
        "dva" | "dvije" | "dve" => (2, Unit),
        "tri" => (3, Unit),
        "četiri" => (4, Unit),
        "pet" => (5, Unit),
        "šest" => (6, Unit),
        "sedam" => (7, Unit),
        "osam" => (8, Unit),
        "devet" => (9, Unit),
        "deset" => (10, Teen),
        "jedanaest" => (11, Teen),
        "dvanaest" => (12, Teen),
        "trinaest" => (13, Teen),
        "četrnaest" => (14, Teen),
        "petnaest" => (15, Teen),
        "šesnaest" => (16, Teen),
        "sedamnaest" => (17, Teen),
        "osamnaest" => (18, Teen),
        "devetnaest" => (19, Teen),
        "dvadeset" => (20, Ten),
        "trideset" => (30, Ten),
        "četrdeset" => (40, Ten),
        "pedeset" => (50, Ten),
        "šezdeset" => (60, Ten),
        "sedamdeset" => (70, Ten),
        "osamdeset" => (80, Ten),
        "devedeset" => (90, Ten),
        "sto" | "stotinu" => (100, Hundred),
        "dvjesto" | "dvjesta" | "dvesto" | "dvesta" => (200, Hundred),
        "tristo" | "trista" => (300, Hundred),
        "četiristo" | "četristo" => (400, Hundred),
        "petsto" => (500, Hundred),
        "šeststo" | "šesto" => (600, Hundred),
        "sedamsto" => (700, Hundred),
        "osamsto" => (800, Hundred),
        "devetsto" => (900, Hundred),
        "tisuća" | "tisuću" | "tisuće" | "hiljada" | "hiljadu" | "hiljade" => (1000, Thousand),
        _ => return None,
    })
}

fn unit_symbol(word: &str) -> Option<&'static str> {
    Some(match word {
        "miligram" | "miligrama" | "miligrami" => "mg",
        "gram" | "grama" | "grami" => "g",
        "kilogram" | "kilograma" | "kilogrami" => "kg",
        "mililitar" | "mililitra" | "mililitara" => "ml",
        "centimetar" | "centimetra" | "centimetara" => "cm",
        "milimetar" | "milimetra" | "milimetara" => "mm",
        "posto" | "procenat" | "procenta" | "procenata" => "%",
        _ => return None,
    })
}

/// "dvadeset petog maja", "dvije tisuće dvadeset šeste", "devetsto šezdesetih"
fn is_ordinal(word: &str) -> bool {
    const TENS: [&str; 8] = [
        "dvadeset", "trideset", "četrdeset", "pedeset", "šezdeset", "sedamdeset", "osamdeset", "devedeset",
    ];
    if TENS.iter().any(|t| word.len() > t.len() && word.starts_with(t)) {
        return true;
    }
    const STEMS: [&str; 20] = [
        "prv", "drug", "treć", "četvrt", "pet", "šest", "sedm", "osm", "devet", "deset", "jedanaest",
        "dvanaest", "trinaest", "četrnaest", "petnaest", "šesnaest", "sedamnaest", "osamnaest",
        "devetnaest", "tisućit",
    ];
    const ENDINGS: [&str; 12] = ["i", "a", "o", "e", "u", "og", "oga", "om", "ome", "oj", "ih", "im"];
    STEMS.iter().any(|s| word.strip_prefix(s).is_some_and(|rest| ENDINGS.contains(&rest)))
}

struct Token<'a> {
    prefix: &'a str,
    word: String,
    suffix: &'a str,
    raw: &'a str,
}

fn tokenize(text: &str) -> Vec<Token<'_>> {
    text.split_whitespace()
        .map(|raw| {
            let start = raw.find(char::is_alphanumeric).unwrap_or(raw.len());
            let end = raw.rfind(char::is_alphanumeric).map_or(start, |i| {
                i + raw[i..].chars().next().map_or(0, char::len_utf8)
            });
            Token { prefix: &raw[..start], word: raw[start..end].to_lowercase(), suffix: &raw[end..], raw }
        })
        .collect()
}

/// Reads one number starting at `at`. Returns its value and how many words it uses.
fn read_number(tokens: &[Token], at: usize) -> Option<(u32, usize)> {
    let (mut value, mut last) = number_word(&tokens.get(at)?.word)?;
    let mut thousands = None;
    if last == Kind::Thousand {
        thousands = Some(value);
        value = 0;
    }
    let mut used = 1;
    loop {
        if !tokens[at + used - 1].suffix.is_empty() {
            break;
        }
        // "dvadeset i pet"
        let skip = usize::from(last == Kind::Ten && tokens.get(at + used).is_some_and(|t| t.word == "i" && t.suffix.is_empty()));
        let Some(next) = tokens.get(at + used + skip).filter(|t| t.prefix.is_empty()) else { break };
        let Some((n, kind)) = number_word(&next.word) else { break };
        let fits = match kind {
            Kind::Thousand => thousands.is_none() && value > 0,
            Kind::Hundred => last == Kind::Thousand,
            Kind::Ten | Kind::Teen => matches!(last, Kind::Thousand | Kind::Hundred),
            Kind::Unit => n > 0 && matches!(last, Kind::Thousand | Kind::Hundred | Kind::Ten),
        };
        if !fits || (skip == 1 && kind != Kind::Unit) {
            break;
        }
        if kind == Kind::Thousand {
            thousands = Some(value * 1000);
            value = 0;
        } else {
            value += n;
        }
        last = kind;
        used += 1 + skip;
    }
    Some((thousands.unwrap_or(0) + value, used))
}

pub fn format_numbers(text: &str) -> String {
    let tokens = tokenize(text);
    let mut out: Vec<String> = Vec::new();
    let mut pressure = false;
    let mut i = 0;
    while i < tokens.len() {
        let token = &tokens[i];
        if matches!(token.word.as_str(), "tlak" | "tlaka" | "pritisak" | "pritiska") {
            pressure = true;
        }
        let Some((value, used)) = read_number(&tokens, i) else {
            if token.suffix.contains(['.', '!', '?', ';']) {
                pressure = false;
            }
            out.push(token.raw.to_string());
            i += 1;
            continue;
        };
        let end = i + used;
        let open = tokens[end - 1].suffix.is_empty();

        // Part of an ordinal, so the digits would change its meaning.
        if open && tokens.get(end).is_some_and(|t| is_ordinal(&t.word)) {
            out.extend(tokens[i..=end].iter().map(|t| t.raw.to_string()));
            i = end + 1;
            continue;
        }

        // "tlak sto četrdeset sa devedeset" or "tlak sto dvadeset osamdeset"
        if pressure && open {
            let skip = usize::from(tokens.get(end).is_some_and(|t| {
                t.suffix.is_empty() && matches!(t.word.as_str(), "sa" | "s" | "na" | "kroz" | "preko")
            }));
            if let Some((low, low_used)) = read_number(&tokens, end + skip) {
                let stop = end + skip + low_used;
                let more = tokens[stop - 1].suffix.is_empty() && read_number(&tokens, stop).is_some();
                if (70..=260).contains(&value) && (30..=160).contains(&low) && low < value && !more {
                    out.push(format!("{}{value}/{low}{}", token.prefix, tokens[stop - 1].suffix));
                    pressure = false;
                    i = stop;
                    continue;
                }
            }
        }

        // "trideset sedam zarez dva"
        let decimal = (open && tokens.get(end).is_some_and(|t| {
            t.suffix.is_empty() && matches!(t.word.as_str(), "zarez" | "koma" | "cijela" | "cijelih")
        }))
        .then(|| read_number(&tokens, end + 1))
        .flatten()
        .filter(|&(n, words)| n < 10 && words == 1);
        let (number, stop) = match decimal {
            Some((n, words)) => (format!("{value},{n}"), end + 1 + words),
            None => (value.to_string(), end),
        };
        let open = tokens[stop - 1].suffix.is_empty();

        // Two numbers in a row ("pet deset") have no safe reading.
        if open && read_number(&tokens, stop).is_some() {
            let mut last = stop;
            while let Some((_, n)) = read_number(&tokens, last) {
                last += n;
            }
            out.extend(tokens[i..last].iter().map(|t| t.raw.to_string()));
            i = last;
            continue;
        }
        if let Some((unit, t)) = tokens.get(stop).filter(|_| open).and_then(|t| Some((unit_symbol(&t.word)?, t))) {
            out.push(format!("{}{number} {unit}{}", token.prefix, t.suffix));
            i = stop + 1;
            continue;
        }
        // Single words stay: "sto" is also a table, "šesto" is also "sixth".
        if stop - i == 1 {
            out.push(token.raw.to_string());
        } else {
            out.push(format!("{}{number}{}", token.prefix, tokens[stop - 1].suffix));
        }
        i = stop;
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::format_numbers as f;

    #[test]
    fn formats_doses_and_ages() {
        assert_eq!(f("Pacijent star pedeset osam godina"), "Pacijent star 58 godina");
        assert_eq!(f("amlodipin pet miligrama jednom dnevno."), "amlodipin 5 mg jednom dnevno.");
        assert_eq!(f("dvadeset i pet miligrama, zatim petsto miligrama."), "25 mg, zatim 500 mg.");
        assert_eq!(f("dva zarez pet miligrama"), "2,5 mg");
        assert_eq!(f("temperatura trideset sedam zarez dva."), "temperatura 37,2.");
        assert_eq!(f("dvije tisuće dvadeset šeste i dvije hiljade dvadeset pet"), "dvije tisuće dvadeset šeste i 2025");
        assert_eq!(f("tisuću devetsto šezdeset sedam"), "1967");
        assert_eq!(f("saturacija devedeset osam posto"), "saturacija 98 %");
    }

    #[test]
    fn formats_blood_pressure_only_in_context() {
        assert_eq!(f("Krvni tlak je sto četrdeset sa devedeset."), "Krvni tlak je 140/90.");
        assert_eq!(f("pritisak sto dvadeset osamdeset"), "pritisak 120/80");
        assert_eq!(f("smršao sa sto dvadeset na devedeset pet kilograma"), "smršao sa 120 na 95 kg");
        assert_eq!(f("Tlak uredan. Smršao sa sto dvadeset na devedeset pet"), "Tlak uredan. Smršao sa 120 na 95");
    }

    #[test]
    fn leaves_ambiguous_words() {
        for s in ["dvadeset petog maja", "tisuću devetsto šezdesetih godina", "stavi na sto", "šesto rebro", "jedan pacijent", "dva dana", "pet deset petnaest", "tri puta dnevno", "Bez boli.", ""] {
            assert_eq!(f(s), s);
        }
    }
}
