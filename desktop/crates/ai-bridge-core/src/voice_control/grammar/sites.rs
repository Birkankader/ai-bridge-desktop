//! Sites by the names the user has for them: `Jenkins'e git` goes to the address that `buraya Jenkins de`
//! or `Jenkins'in adresi ci.example.com` gave the name to, and `Bitbucket'ı aç` to the user's own server.

use super::{act, address, fold, names, Local, Moment, Words, SITES};
use serde_json::json;

/// The longest name and address of a site, in words.
const MOST_WORDS: usize = 4;
/// Endings that a speech model may write as a word: `Jenkins i aç`.
const LOOSE_ENDINGS: &[&str] = &[
    "i", "u", "e", "a", "yi", "yu", "ye", "ya", "ni", "nu", "ne", "na",
];

/// A site under its name, as it stands among the remembered things.
pub fn kept(text: &str) -> Option<(&str, &str)> {
    let (name, url) = text.split_once(": ")?;
    let web = url.starts_with("http://") || url.starts_with("https://");
    (web && !name.is_empty() && !url.contains(char::is_whitespace)).then_some((name, url))
}

/// The server an address leads to.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

/// The address of the site with one of these names among `own`.
pub fn own(names: &[String], own: &[(String, String)]) -> Option<String> {
    own.iter()
        .find(|(site, _)| names.contains(&fold(site)))
        .map(|(_, url)| url.clone())
}

/// The address of a site everybody knows.
pub fn known(names: &[String]) -> Option<String> {
    SITES
        .iter()
        .find(|(site, _)| names.iter().any(|name| name == site))
        .map(|(_, url)| (*url).to_owned())
}

/// `Jenkins'e git`, `ci.example.com adresini aç`, `go to Jenkins`. Any other name is not decided here.
pub(super) fn go(words: &Words, moment: &Moment) -> Option<Local> {
    let place = words
        .before_any(&[
            "adresini ac",
            "sitesini ac",
            "sayfasini ac",
            "adresine git",
            "sitesine git",
            "sayfasina git",
            "adresine gir",
            "sitesine gir",
            "sayfasina gir",
            "uygulamasini ac",
            "programini ac",
            "ac",
            "baslat",
            "git",
            "gir",
        ])
        .or_else(|| {
            words.after_any(&[
                "go to the",
                "go to",
                "take me to",
                "open up",
                "open the",
                "open",
                "launch",
                "start",
                "visit",
            ])
        })
        .filter(|place| !place.is_empty() && place.len() <= MOST_WORDS)?;
    if let Some(url) = address(&place) {
        return act(json!({ "do": "open_url", "url": url }));
    }
    let mut names = names(&place.joined());
    let bare = place.before_any(LOOSE_ENDINGS);
    names.extend(bare.filter(|name| !name.is_empty()).map(|n| n.joined()));
    if let Some(url) = own(&names, &moment.sites) {
        return Some(Local::Site(url));
    }
    let url = known(&names)?;
    Some(Local::Open {
        names,
        url: Some(url),
    })
}

/// `Buraya Jenkins de` names the page in front.
pub(super) fn name(words: &Words) -> Option<Local> {
    let name = words
        .after_any(&[
            "buraya",
            "bu sayfaya",
            "bu siteye",
            "bu adrese",
            "bu sekmeye",
        ])
        .and_then(|rest| {
            let said = &[
                "de",
                "diyelim",
                "deyelim",
                "diyecegim",
                "diyorum",
                "adini ver",
                "ismini ver",
                "adini verelim",
            ];
            rest.before_any(said).or_else(|| without_de(&rest))
        })
        .or_else(|| {
            let rest = words.after_any(&["bu sayfayi", "bu siteyi", "bu adresi", "burayi"])?;
            // Not `olarak kaydet`: that is how a page is saved as a PDF.
            rest.before_any(&[
                "olarak hatirla",
                "olarak ogren",
                "olarak adlandir",
                "diye hatirla",
                "diye ogren",
                "diye adlandir",
                "adiyla hatirla",
            ])
        })
        .or_else(|| {
            let rest = words.after_any(&[
                "bu sayfanin adi",
                "bu sitenin adi",
                "bu adresin adi",
                "buranin adi",
            ])?;
            rest.before("olsun")
        })
        .or_else(|| {
            words.after_any(&[
                "call this page",
                "call this site",
                "call this address",
                "name this page",
                "name this site",
                "remember this page as",
                "remember this site as",
                "remember this address as",
            ])
        })?;
    let fits = !name.is_empty() && name.len() <= MOST_WORDS;
    fits.then(|| Local::NameSite {
        name: name.text(),
        url: None,
    })
}

/// `Buraya Jenkins'de`: how a speech model may write `buraya Jenkins de`.
fn without_de(words: &Words) -> Option<Words> {
    let last = words.folded.last()?;
    let (stem, ending) = last.rsplit_once('\'')?;
    if stem.is_empty() || !["de", "da", "te", "ta"].contains(&ending) {
        return None;
    }
    Some(without_ending(words))
}

/// The words with what stands behind the apostrophe of the last one left out.
fn without_ending(words: &Words) -> Words {
    let mut words = words.clone();
    let last = [words.raw.last_mut(), words.folded.last_mut()];
    for word in last.into_iter().flatten() {
        let apostrophe = word.rfind(['\'', '’', '‘', '`']);
        if let Some(at) = apostrophe.filter(|at| *at > 0) {
            word.truncate(at);
        }
    }
    words
}

/// `Jenkins'in adresi ci.example.com`, `Jenkins deyince ci.example.com'u aç`: a name and its address.
pub(super) fn told(words: &Words) -> Option<Local> {
    let (name, place) = (1..words.len())
        .find(|at| {
            let word = words.folded[*at].as_str();
            ["adresi", "sitesi", "deyince", "dedigimde", "dersem"].contains(&word)
        })
        .map(|at| (words.slice(0, at), words.slice(at + 1, words.len())))
        .or_else(|| {
            let rest = words.after_any(&["the address of", "address of", "when i say"])?;
            let at = (1..rest.len()).find(|at| ["is", "open"].contains(&&*rest.folded[*at]))?;
            Some((rest.slice(0, at), rest.slice(at + 1, rest.len())))
        })?;
    let place = place
        .before_any(&[
            "olsun",
            "adresini ac",
            "adresine git",
            "sitesini ac",
            "sitesine git",
            "ac",
            "git",
        ])
        .unwrap_or(place);
    let url = address(&place)?;
    let name = without_ending(&name);
    if name.is_empty() {
        return None;
    }
    (name.len() <= MOST_WORDS).then(|| Local::NameSite {
        name: name.text(),
        url: Some(url),
    })
}

#[cfg(test)]
mod tests {
    use super::super::{read, Command};
    use super::*;
    use serde_json::Value;

    fn said(text: &str) -> Option<Local> {
        let moment = Moment {
            sites: vec![
                ("Jenkins".into(), "http://ci.example.com/job/Main".into()),
                (
                    "Derleme sunucusu".into(),
                    "https://build.example.com".into(),
                ),
                ("Bitbucket".into(), "https://git.example.com".into()),
            ],
            ..Moment::default()
        };
        match read(text, &moment)? {
            Command::Do(mut steps) if steps.len() == 1 => steps.pop(),
            other => panic!("{text}: {other:?}"),
        }
    }

    fn named(name: &str, url: Option<&str>) -> Option<Local> {
        Some(Local::NameSite {
            name: name.into(),
            url: url.map(str::to_owned),
        })
    }

    #[test]
    fn a_site_of_the_users_own_opens_by_its_name() {
        for text in [
            "Bitbucket'a git",
            "Bitbucket\u{2019}a git.",
            "Bitbucket'ı aç",
            "bitbucketa git",
            "Bitbucket sitesini aç",
            "Bitbucket i aç",
            "Bitbucket'a gider misin",
            "go to Bitbucket",
            "open bitbucket please",
        ] {
            let site = Local::Site("https://git.example.com".into());
            assert_eq!(said(text), Some(site), "{text}");
        }
        assert_eq!(
            said("Bitbucket'ı ayrı tarayıcıda aç"),
            Some(Local::OwnBrowser(Some("https://git.example.com".into())))
        );
        // Something in it is not the site.
        let inside = said("Bitbucket'taki son isteği aç");
        assert!(!matches!(inside, Some(Local::Site(_))), "{inside:?}");
        for text in ["Derleme sunucusuna git", "Derleme sunucusunu aç"] {
            let site = Local::Site("https://build.example.com".into());
            assert_eq!(said(text), Some(site), "{text}");
        }
    }

    #[test]
    fn an_address_and_a_site_everybody_knows_are_gone_to() {
        for (text, url) in [
            ("https://a.example.com adresini aç", "https://a.example.com"),
            (
                "http://a.example.com/Job/Ana?id=B adresine git",
                "http://a.example.com/Job/Ana?id=B",
            ),
            ("GitHub.com/Rust'a git", "https://github.com/Rust"),
            ("example nokta com'a git", "https://example.com"),
        ] {
            let Some(Local::Act(step)) = said(text) else {
                panic!("{text}: {:?}", said(text));
            };
            assert_eq!(step["url"], Value::from(url), "{text}");
        }
        assert!(matches!(
            said("YouTube'a git"),
            Some(Local::Open { url: Some(url), .. }) if url.contains("youtube")
        ));
        // Where any other name leads takes a look.
        for text in ["ayarlar sayfasına git", "go to the second tab", "eve git"] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    #[test]
    fn the_page_in_front_gets_a_name() {
        for text in [
            "Buraya Jenkins de",
            "Buraya Jenkins'de.",
            "bu sayfaya Jenkins diyelim",
            "Bu siteyi Jenkins olarak hatırla",
            "Bu sitenin adı Jenkins olsun",
            "call this page Jenkins",
            "remember this site as Jenkins",
        ] {
            assert_eq!(said(text), named("Jenkins", None), "{text}");
        }
        assert_eq!(
            said("Buraya derleme sunucusu de"),
            named("derleme sunucusu", None)
        );
        for text in [
            "bu sayfayı PDF olarak kaydet",
            "bu sayfanın adı ne",
            "bu sayfayı özetle",
            "save this page as PDF",
        ] {
            assert!(
                !matches!(said(text), Some(Local::NameSite { .. })),
                "{text}"
            );
        }
    }

    #[test]
    fn an_address_told_with_its_name_is_kept_under_it() {
        for text in [
            "Nexus'un adresi https://nexus.example.com/Repo",
            "Şunu hatırla: Nexus'un adresi https://nexus.example.com/Repo",
            "Nexus deyince https://nexus.example.com/Repo adresini aç",
            "Bunu hatırla: Nexus dediğimde https://nexus.example.com/Repo adresine git",
            "remember that the address of Nexus is https://nexus.example.com/Repo",
            "when I say Nexus open https://nexus.example.com/Repo",
        ] {
            let url = Some("https://nexus.example.com/Repo");
            assert_eq!(said(text), named("Nexus", url), "{text}");
        }
        assert_eq!(said("Nexus'un adresi ne"), None);
        assert_eq!(
            said("Şunu hatırla: Ali'nin adresi Ankara"),
            Some(Local::Remember("Ali'nin adresi Ankara".into()))
        );
    }

    #[test]
    fn only_a_name_with_an_address_is_a_site() {
        assert_eq!(
            kept("Jenkins: http://ci.example.com"),
            Some(("Jenkins", "http://ci.example.com"))
        );
        for other in ["tarayıcım: Edge", "https://a.example.com", "a: https://b c"] {
            assert_eq!(kept(other), None, "{other}");
        }
    }
}
