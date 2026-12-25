//! The English words that people who make software say in Turkish sentences, and what becomes of them
//! when they are heard: a speech model writes `metirmost` for `Mattermost` and `anriyel encin` for
//! `Unreal Engine`. Each word is here with how it sounds, spelled the Turkish way; what was heard and
//! sounds enough like one is written as the word.
//!
//! A sound that is a Turkish word is left out (`branş` of `branch`), and so is a word that has no other
//! (`bug` is heard as `bağ`, `build it` as `bildi`): what the user said must never turn into something
//! else.

use super::grammar::fold;
use std::sync::LazyLock;

/// A word as it is written, and how it sounds; several ways with `|` between them.
const WORDS: &[(&str, &str)] = &[
    // Mail, talk and meetings.
    ("Mattermost", "metirmost|matırmost|metırmos"),
    ("Outlook", "autluk|avutluk|avluk|altluk"),
    ("Skype", "skayp|iskayp"),
    ("Slack", "slek|sılek|slak"),
    ("Teams", "tims|timz"),
    ("Discord", "diskort|diskord"),
    ("Telegram", "telegram"),
    ("WhatsApp", "vatsap|votsap|vatsep"),
    ("LinkedIn", "linkdin|linktin"),
    ("mail", "meyl"),
    ("e-mail", "imeyl"),
    ("Gmail", "cimeyl"),
    ("inbox", "inboks"),
    ("chat", "çet"),
    ("channel", "çenıl"),
    ("thread", "tıred"),
    ("feedback", "fidbek"),
    ("deadline", "dedlayn"),
    ("daily", "deyli"),
    ("stand-up", "stendap"),
    ("screenshot", "skrinşot|sikrinşot|skrinşat"),
    ("Zoom", "zum"),
    ("Google Meet", "gugıl mit"),
    ("Google Calendar", "gugıl kalendır"),
    ("Microsoft Teams", "maykrosoft tims"),
    ("Skype for Business", "skayp for biznıs|skayp for biznes"),
    ("Webex", "vebeks"),
    ("Messenger", "mesıncır"),
    ("Facebook", "feysbuk"),
    ("Instagram", "instıgrem|instegrem"),
    ("Twitter", "tıvitır|tivitır|tuvitır"),
    ("Reddit", "redit"),
    ("Pinterest", "pintırest"),
    ("TikTok", "tiktok|tik tok"),
    ("Twitch", "tıviç|tviç"),
    ("Netflix", "netfliks|nefliks"),
    ("AnyDesk", "enidesk|eni desk"),
    ("TeamViewer", "timvivır|tim vivır|timviyuvır|tim viyuvır"),
    ("calendar", "kalendır"),
    ("invite", "invayt"),
    ("reminder", "rimayndır"),
    ("notification", "notifikeyşın"),
    ("schedule", "skecul|şedul|skaçul"),
    ("event", "ivent"),
    ("follow-up", "folov ap|folo ap"),
    ("newsletter", "nüvsletır|nyuzletır"),
    ("workshop", "vörkşop|vorkşop"),
    ("onboarding", "onbording"),
    ("brainstorming", "breynstorming"),
    ("remote", "rimot|rimout"),
    ("home office", "hom ofis|houm ofis"),
    ("freelance", "frilens"),
    ("freelancer", "frilensır"),
    ("startup", "startap|sıtartap"),
    ("business", "biznıs|biznes"),
    ("roadmap", "rodmep|roudmep"),
    ("milestone", "maylston|maylstoun"),
    ("checklist", "çeklist|çek list"),
    ("support", "saport"),
    ("manager", "menıcır"),
    ("project", "procekt"),
    ("project manager", "procekt menıcır"),
    ("product", "prodakt"),
    ("product owner", "prodakt ovnır"),
    ("product manager", "prodakt menıcır"),
    ("scrum", "skram|sıkram"),
    ("Scrum Master", "skram mastır|sıkram mastır"),
    ("team lead", "tim lid"),
    ("story point", "stori poynt"),
    ("ticket", "tikıt|tiket"),
    ("developer", "divelopır|developır|dıvelopır"),
    ("engineer", "encinir"),
    ("owner", "ovnır"),
    ("user", "yuzır"),
    ("attachment", "etaçmınt"),
    ("forward", "forvırd|forvörd"),
    ("draft", "dreft"),
    ("approve", "epruv"),
    ("reject", "ricekt"),
    ("priority", "prayoriti"),
    ("status", "steytıs|sıteytıs"),
    ("planning", "plening"),
    ("refinement", "rifaynmınt"),
    ("estimate", "estimeyt"),
    ("assign", "ısayn|asayn"),
    ("assignee", "asayni"),
    ("comment", "koment|komınt"),
    // Browsers and the web.
    ("Chrome", "krom|kırom|kroum"),
    ("Brave", "breyv|bıreyv|breyf"),
    ("Firefox", "fayırfoks|fayrfoks|fayerfoks"),
    ("Safari", "safari"),
    ("YouTube", "yutub|yutyub"),
    ("Google", "gugıl|gugul"),
    ("Google Drive", "gugıl drayv"),
    ("Stack Overflow", "stek overflov|stek ovırflov"),
    ("ChatGPT", "çet cipiti|çet ci pi ti"),
    ("Claude", "klod|kloud"),
    ("Copilot", "kopaylıt|kopaylot"),
    ("Gemini", "ceminay"),
    ("browser", "bravzır|brauzır"),
    ("localhost", "lokalhost"),
    ("Google Chrome", "gugıl krom"),
    ("Google Maps", "gugıl meps|gugıl maps"),
    ("Google Docs", "gugıl doks"),
    ("Google Sheets", "gugıl şits"),
    ("Google Translate", "gugıl trensleyt"),
    ("DuckDuckGo", "dakdakgo|dak dak go"),
    ("YouTube Music", "yutub müzik"),
    ("OpenAI", "opın ey ay|open ey ay"),
    ("Claude Code", "klod kod|kloud kod"),
    ("OpenCode", "opın kod"),
    ("Perplexity", "pörpleksiti|perpleksiti"),
    ("Midjourney", "midcörni|midcörney"),
    ("DeepSeek", "dipsik"),
    ("Hugging Face", "haging feys"),
    ("AI Bridge", "ey ay bric|ey ay bıric"),
    ("incognito", "inkognito"),
    ("bookmark", "bukmark"),
    ("homepage", "hompeyc|houmpeyc"),
    ("website", "vebsayt|veb sayt"),
    ("login", "logın|login"),
    ("sign in", "sayn in"),
    ("sign up", "sayn ap"),
    ("password", "pasvörd|pesvörd"),
    ("username", "yuzırneym|yuzır neym"),
    ("account", "ekaunt|ıkaunt"),
    ("search", "sörç"),
    ("search bar", "sörç bar"),
    ("online", "onlayn"),
    ("offline", "oflayn"),
    ("live", "layv"),
    ("stream", "strim|sıtrim"),
    ("streaming", "striming|sıtriming"),
    ("playlist", "pleylist"),
    ("subscribe", "sabskrayb"),
    ("like", "layk"),
    ("share", "şeyr"),
    ("hashtag", "heştek|heşteg"),
    ("cookie", "kuki"),
    ("session", "seşın"),
    ("domain", "domeyn"),
    ("subdomain", "sabdomeyn"),
    ("hosting", "hosting"),
    ("Apple", "epıl"),
    ("App Store", "ep stor|ap stor"),
    ("Play Store", "pley stor"),
    ("Google Play", "gugıl pley"),
    ("Google Photos", "gugıl fotos"),
    ("Yandex", "yandeks"),
    ("Disney Plus", "dizni plas"),
    ("Prime Video", "praym video"),
    ("Whisper", "vispır|visper"),
    ("GitHub Copilot", "githab kopaylıt"),
    ("AI", "ey ay"),
    ("player", "pleyır"),
    ("volume", "volyum"),
    ("recording", "rikording"),
    // Office.
    ("Excel", "eksel|iksel"),
    (
        "PowerPoint",
        "pavırpoint|pauırpoynt|pavır poynt|pover point",
    ),
    ("OneNote", "vannot|van nout"),
    ("OneDrive", "vandrayv|van drayv"),
    ("SharePoint", "şerpoynt|şeyrpoynt"),
    ("Power BI", "pavır bi ay"),
    ("Dropbox", "dropboks|dıropboks"),
    ("Notion", "noşın|nouşın"),
    ("Spotify", "spotifay|sıpotifay|ispotifay"),
    ("Word", "vörd|vord"),
    ("Microsoft", "maykrosoft|maykırosoft|mikrosoft"),
    ("Microsoft Word", "maykrosoft vörd|maykrosoft vord"),
    ("Microsoft Store", "maykrosoft stor"),
    ("Trello", "trelo|tırelo"),
    ("Canva", "kanva"),
    ("Evernote", "evırnot|evırnout"),
    ("Obsidian", "obsidiyın|obsidyın"),
    ("Acrobat Reader", "akrobat ridır"),
    ("presentation", "prezinteyşın|prezenteyşın"),
    ("report", "riport"),
    ("invoice", "invoys"),
    ("payment", "peymınt"),
    ("subscription", "sabskripşın"),
    ("trial", "trayıl"),
    ("spreadsheet", "spredşit"),
    ("WordPad", "vördped|vordped"),
    // Making software.
    (
        "Visual Studio",
        "vijuıl stüdyo|vizual stüdyo|viculıl stüdyo",
    ),
    ("Visual Studio Code", "vijuıl stüdyo kod|vizual stüdyo kod"),
    ("VS Code", "vi es kod"),
    ("IntelliJ", "intelicey|inteliçey"),
    (
        "IntelliJ IDEA",
        "intelicey aydia|intelicey idea|inteli j idea|intel gidi|intel gidi h|intel cidi",
    ),
    ("PyCharm", "payçarm"),
    ("WebStorm", "vebstorm"),
    ("Android Studio", "endroyd stüdyo|android stüdyo"),
    ("Eclipse", "eklips|iklips"),
    ("Cursor", "körsır|kursır"),
    ("Notepad", "notped|noutped"),
    ("Skydive", "skaydayv|skaydayf|skaydiv|spaydi|spidy"),
    ("PowerShell", "pavırşel|pauırşel"),
    ("Git Bash", "git beş"),
    ("GitHub", "githab"),
    ("GitLab", "gitleb"),
    ("Bitbucket", "bitbakıt|bitbaket"),
    ("Jira", "cira|ciıra"),
    ("Confluence", "konfluıns|konfluens"),
    ("Jenkins", "cenkins"),
    ("Docker", "dokır|dakır"),
    ("Kubernetes", "kubernetis|kubernıtis"),
    ("Postman", "postmen|poustmen"),
    ("Swagger", "svegır|sıvegır"),
    ("Grafana", "grafana"),
    ("DBeaver", "dibivır|di bivır"),
    ("PostgreSQL", "postgre es kü el|postgreskuel"),
    ("MySQL", "may es kü el|mayeskuel"),
    ("SQL", "eskuel|es kü el|sikuel"),
    ("MongoDB", "mongo dibi|mongo di bi"),
    ("Elasticsearch", "ilastik sörç|elastik sörç"),
    ("Linux", "linuks"),
    ("Python", "paytın|payton"),
    ("JavaScript", "cavaskript|cava skript"),
    ("TypeScript", "taypskript|tayp skript"),
    ("React", "riekt|riyekt"),
    ("Angular", "engülır|engulır"),
    ("Node.js", "nod cey es|noud cey es"),
    ("Spring Boot", "spring but|sipring but"),
    ("JSON", "ceysın|ceyson"),
    ("API", "eypiay|ey pi ay"),
    ("commit", "kommit|komit"),
    ("merge", "mörc|mörç"),
    ("merge request", "mörc rikuest|mörç rikuest"),
    ("pull request", "pul rikuest|pul rikuvest"),
    ("push", "puş"),
    ("rebase", "ribeyz|ribeys"),
    ("repository", "ripozitori|repozitori"),
    ("deploy", "diploy|deploy"),
    ("release", "rilis|riliz"),
    ("rollback", "rolbek|roulbek"),
    ("backend", "bekend|bek end"),
    ("frontend", "frontend|fırontend"),
    ("framework", "freymvörk|fıreymvörk"),
    ("workflow", "vörkflov"),
    ("pipeline", "payplayn"),
    ("workspace", "vörkspeys"),
    ("component", "kompounent"),
    ("server", "sörvır|servır"),
    ("client", "klayınt|kılayınt"),
    ("database", "deytabeys|databeys"),
    ("query", "kueri|kuveri"),
    ("endpoint", "endpoynt|end poynt"),
    ("request", "rikuest|rikuvest"),
    ("response", "rispons"),
    ("token", "tokın|toukın"),
    ("logout", "logaut"),
    ("debug", "dibag"),
    ("issue", "işyu"),
    ("backlog", "beklog"),
    ("review", "rivyu|riviyu"),
    ("code review", "kod rivyu|koud rivyu"),
    ("feature", "fiçır|fiyçır"),
    ("bugfix", "bagfiks"),
    ("hotfix", "hatfiks|hotfiks"),
    ("refactor", "rifektır|rifaktör"),
    ("unit test", "yunit test"),
    ("staging", "steycing"),
    ("production", "prodakşın|pırodakşın"),
    ("environment", "envayrınmınt|envayrımınt"),
    ("interface", "intırfeys"),
    ("library", "laybreri|laybrıri"),
    ("package", "pekıc"),
    ("script", "skript|sikript"),
    ("software", "softveyr|softver"),
    ("hardware", "hardveyr|hardver"),
    ("JetBrains", "cetbreyns|cet breyns"),
    ("JetBrains Toolbox", "cetbreyns tulboks|cet breyns tulboks"),
    ("Toolbox", "tulboks"),
    ("Rider", "raydır"),
    ("GoLand", "golend"),
    ("DataGrip", "deytagrip|datagrip"),
    ("ReSharper", "rişarpır"),
    ("Sublime Text", "sablaym tekst"),
    ("Windsurf", "vindsörf"),
    ("Git status", "git steytıs"),
    ("GitHub Desktop", "githab desktap|githab desktop"),
    (
        "Docker Desktop",
        "dokır desktap|dokır desktop|dakır desktop",
    ),
    ("Docker Compose", "dokır kompoz|dokır kompouz"),
    ("Keycloak", "kiklok|kiklouk|ki klok"),
    ("SonarQube", "sonarkyub|sonar kyub"),
    ("RabbitMQ", "rebit em kyu"),
    ("Nginx", "encin eks"),
    ("Apache", "apaçi|epeçi"),
    ("Tomcat", "tomket"),
    ("Ansible", "ensıbıl"),
    ("Prometheus", "promityus"),
    ("Sentry", "sentri"),
    ("Azure", "ejır"),
    ("AWS", "ey dabılyu es"),
    ("Firebase", "fayırbeys|fayrbeys"),
    ("Supabase", "supabeys"),
    ("Vercel", "vörsel"),
    ("Netlify", "netlifay"),
    ("Next.js", "nekst cey es"),
    ("Vue.js", "vyu cey es|viyu cey es"),
    ("Svelte", "svelt"),
    ("Webpack", "vebpek"),
    ("Tailwind", "teylvind|teylvınd"),
    ("Bootstrap", "butstrep|butstrap|butsıtrep"),
    ("jQuery", "cey kueri"),
    ("Django", "cango"),
    ("Flask", "flesk|fılesk"),
    ("FastAPI", "fest eypiay|fest ey pi ay"),
    ("Hibernate", "haybırneyt"),
    ("Gradle", "greydıl|gredıl"),
    ("TensorFlow", "tensorflov|tensır flov"),
    ("PyTorch", "paytorç|pay torç"),
    ("NumPy", "nampay|numpay"),
    ("LangChain", "lengçeyn"),
    ("Flutter", "flatır"),
    ("React Native", "riekt neytiv|riyekt neytiv"),
    ("Storybook", "storibuk|stori buk"),
    ("Playwright", "pleyrayt"),
    ("Cypress", "saypres|saypıres"),
    ("GraphQL", "grafkuel|graf kyu el"),
    ("REST API", "rest eypiay|rest ey pi ay"),
    ("WebSocket", "vebsoket|vebsakıt|veb soket"),
    ("webhook", "vebhuk|veb huk"),
    ("Java", "cava"),
    ("Swift", "svift"),
    ("Ruby", "rubi"),
    ("PHP", "pi eyç pi"),
    ("HTML", "eyç ti em el"),
    ("CSS", "si es es"),
    ("XML", "eks em el"),
    ("YAML", "yamıl|yemıl"),
    ("CSV", "si es vi"),
    ("PDF", "pi di ef"),
    ("URL", "yu ar el"),
    ("SSH", "es es eyç"),
    ("VPN", "vi pi en"),
    ("CPU", "si pi yu"),
    ("GPU", "ci pi yu"),
    ("GPT", "ci pi ti"),
    ("MCP", "em si pi"),
    ("SDK", "es di key"),
    ("CRM", "si ar em"),
    (".NET", "dat net|dot net"),
    ("C#", "si şarp"),
    ("C++", "si plas plas|si artı artı"),
    ("fetch", "feç"),
    ("checkout", "çekaut|çek aut|çekavut"),
    ("stash", "steş|sıteş"),
    ("cherry-pick", "çeri pik"),
    ("conflict", "konflikt"),
    ("merge conflict", "mörc konflikt|mörç konflikt"),
    ("tag", "teg"),
    ("squash", "skuaş|sıkuaş"),
    ("patch", "peç"),
    ("hash", "heş"),
    ("changelog", "çeynclog|çeync log"),
    ("release notes", "rilis nouts|riliz nouts|rilis nots"),
    ("version", "vörjın|verjın|vörşın"),
    ("source code", "sors kod"),
    ("open source", "opın sors|open sors"),
    ("compile", "kompayl|kımpayl"),
    ("compiler", "kompaylır"),
    ("runtime", "rantaym|ran taym"),
    ("install", "instol|instal"),
    ("installer", "instolır"),
    ("uninstall", "aninstol"),
    ("setup", "setap|set ap"),
    ("plugin", "plagin|pılagin|plagın"),
    ("extension", "ekstenşın|ikstenşın"),
    ("command", "komend|kımend|kömend"),
    ("command line", "komend layn"),
    ("shell", "şel"),
    ("cache", "keş"),
    ("config", "konfig"),
    ("configuration", "konfigüreyşın"),
    ("directory", "dayrektori"),
    ("backup", "bekap|bek ap"),
    ("restore", "ristor"),
    ("function", "fankşın"),
    ("object", "obcekt"),
    ("array", "erey|ırey"),
    ("integer", "intıcır"),
    ("callback", "kolbek"),
    ("promise", "pramis"),
    ("await", "aveyt|ıveyt"),
    ("exception", "eksepşın|iksepşın"),
    ("warning", "vorning"),
    ("debugger", "dibagır"),
    ("breakpoint", "breykpoynt|bıreykpoynt"),
    ("stack trace", "stek treys"),
    ("memory", "memori"),
    ("memory leak", "memori lik"),
    ("timeout", "taymaut|taym aut"),
    ("header", "hedır"),
    ("payload", "peylod|peyloud"),
    ("middleware", "midılveyr|midılver"),
    ("microservice", "maykrosörvis|maykroservis|maykro servis"),
    ("service", "sörvis"),
    ("cluster", "klastır|kılastır"),
    ("node", "nod|noud"),
    ("deployment", "diploymınt|deploymınt"),
    ("load balancer", "loud balansır|lod balansır"),
    ("proxy", "proksi|praksi"),
    ("firewall", "fayırvol|fayrvol"),
    ("gateway", "geytvey"),
    ("cloud", "klaud"),
    ("bucket", "bakıt"),
    ("storage", "storıc"),
    ("job", "cob"),
    ("worker", "vörkır|vorkır"),
    ("batch", "beç"),
    ("listener", "lisınır"),
    ("handler", "hendlır"),
    ("wrapper", "repır"),
    ("helper", "helpır"),
    ("migration", "migreyşın|maygreyşın"),
    ("join", "coyn|joyn"),
    ("insert", "insört"),
    ("delete", "dilit"),
    ("trigger", "trigır|tırigır"),
    ("stored procedure", "stord prosicır"),
    ("table", "teybıl|teybul"),
    ("primary key", "praymıri ki"),
    ("foreign key", "forın ki"),
    ("transaction", "trenzekşın|tranzekşın"),
    ("connection", "konekşın"),
    ("connection string", "konekşın string|konekşın sıtring"),
    ("dependency", "dipendınsi|dependınsi"),
    (
        "dependency injection",
        "dipendınsi incekşın|dependınsi incekşın",
    ),
    ("abstract", "ebstrekt|ebstrakt"),
    ("public", "pablik"),
    ("private", "prayvıt|pırayvıt"),
    ("protected", "protektıd|protektid"),
    ("override", "ovırrayd|overrayd"),
    ("return", "ritörn|rıtörn"),
    ("undefined", "andifaynd"),
    ("true", "tru"),
    ("default", "difolt|defolt"),
    ("switch", "sviç|sıviç"),
    ("break", "breyk"),
    ("upgrade", "apgreyd"),
    ("downgrade", "davngreyd"),
    ("export", "eksport"),
    ("input", "inpıt"),
    ("output", "autput|avutput"),
    ("filter", "filtır"),
    ("parser", "parsır"),
    ("rendering", "rendıring"),
    ("refresh", "rifreş|refreş"),
    ("reload", "rilod|riloud"),
    ("restart", "ristart"),
    ("snapshot", "snepşot|sınepşot"),
    ("preview", "privyu|priviyu"),
    ("overview", "ovırvyu|ovırviyu"),
    ("benchmark", "bençmark"),
    ("best practice", "best prektis"),
    ("use case", "yuz keys"),
    ("sandbox", "sendboks|sentboks"),
    ("playground", "pleygraund"),
    ("permission", "pörmişın|permişın"),
    ("security", "sikyuriti|sekyuriti"),
    ("encryption", "inkripşın|enkripşın"),
    ("hacker", "hekır"),
    ("network", "netvörk|netvork"),
    ("prompt", "prampt|promt"),
    ("agent", "eycınt|eycent"),
    ("subagent", "sab eycınt|sabeycınt"),
    ("skill", "skil"),
    ("embedding", "embeding|imbeding"),
    ("context", "kontekst"),
    ("dataset", "deytaset|deyta set"),
    ("data science", "deyta sayıns"),
    ("machine learning", "maşin lörning"),
    ("deep learning", "dip lörning"),
    ("learning", "lörning"),
    ("fine-tuning", "fayn tuning|fayn tyuning"),
    ("reasoning", "rizıning"),
    ("inference", "infırıns"),
    ("chatbot", "çetbot|çet bot"),
    ("automation", "otomeyşın"),
    ("blockchain", "blokçeyn"),
    ("bitcoin", "bitkoyn"),
    ("GitHub Actions", "githab ekşıns"),
    ("branch", "brenç|branç"),
    ("revert", "rivört"),
    ("reset", "riset"),
    ("master", "mastır"),
    ("Oracle", "orakıl|orekıl"),
    ("SQLite", "es kyu el layt|siküel layt"),
    ("SQL Server", "es kyu el sörvır|siküel sörvır"),
    ("Terraform", "teraform"),
    ("Airflow", "eyrflov"),
    ("Xcode", "eks kod"),
    ("npm", "en pi em"),
    ("HTTP", "eyç ti ti pi"),
    ("DNS", "di en es"),
    ("UI", "yu ay"),
    ("UX", "yu eks"),
    ("class", "kles"),
    ("variable", "veriyıbıl"),
    ("value", "velyu"),
    ("method", "metıd"),
    ("loop", "lup"),
    ("boolean", "buliyın"),
    ("schema", "skima|skime"),
    ("encoder", "enkodır"),
    ("bundle", "bandıl"),
    ("resolve", "rizolv"),
    ("asset", "eset"),
    // Files and screens.
    ("file", "fayl"),
    ("folder", "foldır|fouldır"),
    ("download", "davnlod|daunloud"),
    ("upload", "aplod|aploud"),
    ("update", "apdeyt"),
    ("dashboard", "deşbord|deşbort"),
    ("layout", "leyaut|leyavut"),
    ("template", "templeyt"),
    ("desktop", "desktap"),
    ("File Explorer", "fayl eksplorır|fayl iksplorır"),
    ("Explorer", "eksplorır|iksplorır"),
    ("Windows", "vindovs|vindovz|vindoz"),
    ("Android", "endroyd|androyd"),
    ("iPhone", "ayfon"),
    ("iPad", "aypet|ayped"),
    ("MacBook", "mekbuk"),
    ("Bluetooth", "blutut"),
    ("Wi-Fi", "vayfay|vay fay"),
    ("laptop", "leptop|leptap"),
    ("notebook", "notbuk"),
    ("mouse", "maus"),
    ("keyboard", "kiybord|kibord"),
    ("touchpad", "taçped"),
    ("printer", "printır|pirintır"),
    ("scanner", "skenır"),
    ("webcam", "vebkem"),
    ("headset", "hedset"),
    ("driver", "drayvır|dırayvır"),
    ("drive", "drayv|dırayv"),
    ("router", "ravtır"),
    ("FileZilla", "faylzilla|fayl zilla"),
    ("WinRAR", "vinrar"),
    ("PowerToys", "pavırtoys|pavır toys"),
    ("checkbox", "çekboks|çek boks|çekbaks"),
    ("dropdown", "dropdavn|drapdavn|drop davn"),
    ("combobox", "komboboks"),
    ("textbox", "tekstboks|tekst boks"),
    ("text", "tekst"),
    ("label", "leybıl"),
    ("footer", "futır"),
    ("sidebar", "saydbar|sayd bar"),
    ("navbar", "nevbar"),
    ("toolbar", "tulbar|tul bar"),
    ("tooltip", "tultip"),
    ("pop-up", "popap|pop ap"),
    ("slider", "slaydır|sılaydır"),
    ("scroll", "skrol|sıkrol"),
    ("scrollbar", "skrolbar|skrol bar"),
    ("fullscreen", "fulskrin|ful skrin"),
    ("screen", "skrin|sikrin"),
    ("widget", "vicıt|vidcıt"),
    ("wallpaper", "volpeypır"),
    ("shortcut", "şortkat|şort kat"),
    ("clipboard", "klipbord"),
    ("copy", "kopi"),
    ("paste", "peyst"),
    ("copy paste", "kopi peyst"),
    ("undo", "andu"),
    ("save", "seyv"),
    ("save as", "seyv ez"),
    ("open", "opın"),
    ("cancel", "kensıl"),
    ("submit", "sabmit"),
    ("confirm", "konfırm"),
    ("escape", "eskeyp|iskeyp"),
    ("shift", "şift"),
    ("Caps Lock", "keps lok"),
    ("backspace", "bekspeys|bek speys"),
    ("space", "speys"),
    ("page up", "peyc ap"),
    ("page down", "peyc davn"),
    ("Print Screen", "print skrin"),
    ("drag and drop", "dreg end drop"),
    ("double click", "dabıl klik"),
    ("right click", "rayt klik"),
    ("replace", "ripleys"),
    ("shutdown", "şatdavn|şat davn"),
    ("title", "taytıl"),
    ("subtitle", "sabtaytıl"),
    ("thumbnail", "tambneyl|tamneyl"),
    ("highlight", "haylayt"),
    ("content", "kontent"),
    ("settings", "setings|setıngs"),
    ("Task Manager", "task menıcır|tesk menıcır"),
    ("Control Panel", "kontrol penıl"),
    ("Snipping Tool", "snipin tul|sniping tul"),
    ("Paint", "peynt"),
    ("7-Zip", "sevın zip|seven zip"),
    ("icon", "aykın"),
    ("image", "imıç"),
    ("loading", "louding"),
    ("next", "nekst"),
    ("home", "houm"),
    ("find", "faynd"),
    ("select", "silekt"),
    ("move", "muv"),
    ("resize", "risayz"),
    ("minimize", "minimayz"),
    ("maximize", "meksimayz|maksimayz"),
    // Design and games.
    ("design", "dizayn|dızayn"),
    ("designer", "dizaynır"),
    (
        "Unreal Engine",
        "anriıl encin|anriyel encin|anril encin|unreal encin",
    ),
    ("Unreal", "anriıl|anriyel"),
    ("Unity", "yuniti"),
    ("Blender", "blendır"),
    ("Photoshop", "fotoşop|fotoşap"),
    ("Illustrator", "ilüstreytır|ilastreytır"),
    ("After Effects", "aftır efekts|aftır efekt"),
    ("Premiere", "premiyer|primiyer"),
    ("InDesign", "indizayn"),
    ("render", "rendır"),
    ("Adobe", "adobi|edobi"),
    ("Media Encoder", "midya enkodır|medya enkodır"),
    ("Lightroom", "laytrum|layt rum"),
    ("DaVinci Resolve", "davinçi rizolv"),
    ("Audacity", "odasiti"),
    ("OBS Studio", "o bi es stüdyo"),
    ("SketchUp", "skeçap|sıkeçap|skeç ap"),
    ("SolidWorks", "solidvörks|solid vörks"),
    ("AutoCAD", "otoked|oto ked"),
    ("ArcGIS", "arkcis|ark cis"),
    ("ArcGIS Pro", "arkcis pro|ark cis pro"),
    ("QGIS", "kyu cis|ku cis"),
    ("Steam", "stim|sıtim"),
    ("Epic Games", "epik geyms"),
    ("Unreal Editor", "anriıl editır|anriyel editır"),
    ("editor", "editır"),
    ("Blueprint", "bluprint"),
    ("engine", "encin"),
    ("game", "geym"),
    ("gameplay", "geympley"),
    ("game engine", "geym encin"),
    ("level", "levıl"),
    ("landscape", "lendskeyp"),
    ("viewport", "viyuport|vivport"),
    ("texture", "teksçır|tekstçır"),
    ("mesh", "meş"),
    ("sprite", "sprayt"),
    ("frame", "freym"),
    ("framerate", "freymreyt|freym reyt"),
    ("keyframe", "kifreym|ki freym"),
    ("timeline", "taymlayn|taym layn"),
    ("animation", "enimeyşın|animeyşın"),
    ("wireframe", "vayrfreym|vayırfreym"),
    ("mockup", "mokap|mak ap"),
    ("background", "bekgraund|bekgravnd|bek graund"),
    ("foreground", "forgraund"),
    ("dark mode", "dark mod"),
    ("light mode", "layt mod"),
    ("style", "stayl"),
    ("margin", "marcin"),
    ("padding", "peding"),
    ("border", "bordır"),
    ("shadow", "şedov"),
    ("gradient", "greydiyınt|gradiyınt"),
    ("responsive", "risponsiv"),
    ("Minecraft", "maynkreft|maynkraft"),
    ("Roblox", "robloks"),
    ("Counter-Strike", "kauntır strayk"),
    ("League of Legends", "lig of lecınds"),
];

/// What a Turkish ending is made of, folded: one of each at most, in this order.
const ENDINGS: [&[&str]; 3] = [
    &["ler", "lar"],
    &[
        "imiz", "umuz", "iniz", "unuz", "im", "um", "in", "un", "si", "su", "i", "u",
    ],
    &[
        "yi", "yu", "ni", "nu", "i", "u", "ye", "ya", "ne", "na", "e", "a", "nde", "nda", "de",
        "da", "te", "ta", "nden", "ndan", "den", "dan", "ten", "tan", "nin", "nun", "in", "un",
        "yle", "yla", "le", "la",
    ],
];

/// Turkish words that one of ours and an ending would make, or that one of ours begins like: `yeni test`
/// is no `unit test`.
const TURKISH: [&str; 34] = [
    "bayt", "begen", "bileg", "bilgi", "bulut", "camin", "direktor", "eksen", "isten", "kalem",
    "kalin", "kimin", "kolay", "komite", "konfor", "kredi", "kullan", "kumende", "maas", "mars",
    "pirinc", "plan", "posta", "primd", "primt", "raf", "roman", "seker", "sekli", "silah",
    "sildir", "soru", "transid", "yeni",
];

/// Little words and the words of commands, folded. None of our names has one in it, so a name that seems
/// to go on over one has ended: `IntelliJ ile aç`, `Google ara`.
const LITTLE: [&str; 34] = [
    "ac", "and", "ara", "bir", "bu", "can", "da", "daha", "de", "gec", "gibi", "hem", "her",
    "icin", "icinde", "iki", "ile", "is", "ise", "kadar", "kim", "mi", "nasil", "ne", "saat",
    "sil", "su", "var", "ve", "veya", "ya", "yani", "yaz", "yine",
];

/// The most words a model makes of one name: `alt lukku`, `vi es kod`.
const MOST_WORDS: usize = 4;
/// What letters that differ cost: two vowels that are close, two letters that sound alike, a letter
/// that is easily missed, two other vowels, and any other two.
const CLOSE: usize = 7;
const ALIKE: usize = 8;
const FAINT: usize = 10;
const VOWELS: usize = 12;
const OTHER: usize = 20;

struct Word {
    written: String,
    sounds: Vec<u8>,
    /// How many words it is when it is said.
    said: usize,
}

static KNOWN: LazyLock<Vec<Word>> = LazyLock::new(|| {
    let words = WORDS.iter().flat_map(|(written, said)| {
        said.split('|').map(|said| Word {
            written: (*written).to_owned(),
            sounds: sounds(said),
            said: said.split(' ').count(),
        })
    });
    words.collect()
});

/// The letters that are heard: no accents, no double ones, `x` as the two sounds it is. `ş` and `ç` are
/// `S` and `C`: `puş` is no `pus`.
fn sounds(text: &str) -> Vec<u8> {
    let mut heard: Vec<u8> = Vec::with_capacity(text.len());
    let text: String = text
        .chars()
        .map(|c| match c {
            'ş' | 'Ş' => "S".to_owned(),
            'ç' | 'Ç' => "C".to_owned(),
            c => fold(&c.to_string()),
        })
        .collect();
    for letter in text.bytes().filter(u8::is_ascii_alphanumeric) {
        let letters: &[u8] = match letter {
            b'w' => b"v",
            b'q' => b"k",
            b'x' => b"ks",
            _ => &[letter],
        };
        for letter in letters {
            if heard.last() != Some(letter) {
                heard.push(*letter);
            }
        }
    }
    heard
}

fn is_vowel(letter: u8) -> bool {
    matches!(letter, b'a' | b'e' | b'i' | b'o' | b'u')
}

fn differ(a: u8, b: u8) -> usize {
    let both = |of: &[&[u8]]| of.iter().any(|of| of.contains(&a) && of.contains(&b));
    match a == b {
        true => 0,
        _ if both(&[b"ie", b"ea", b"ou"]) => CLOSE,
        _ if is_vowel(a) && is_vowel(b) => VOWELS,
        _ if both(&[b"bp", b"dt", b"gk", b"vf", b"sz", b"sS", b"cCjS", b"mn"]) => ALIKE,
        _ => OTHER,
    }
}

fn missing(letter: u8) -> usize {
    match letter {
        b'h' | b'g' | b'y' => FAINT,
        _ if is_vowel(letter) => FAINT,
        _ => OTHER,
    }
}

/// How far what was heard is from how a word sounds, in hundredths of the longer one.
fn apart(heard: &[u8], word: &[u8]) -> usize {
    let mut row: Vec<usize> = vec![0];
    for letter in word {
        row.push(row[row.len() - 1] + missing(*letter));
    }
    for a in heard {
        let mut before = row[0];
        row[0] += missing(*a);
        for (at, b) in word.iter().enumerate() {
            let change = before + differ(*a, *b);
            before = row[at + 1];
            row[at + 1] = change.min(before + missing(*a)).min(row[at] + missing(*b));
        }
    }
    row[word.len()] * 100 / (OTHER * heard.len().max(word.len()).max(1))
}

/// How far from a word of so many sounds another may be: a short one with one sound changed is a word
/// of its own.
fn most_apart(sounds: usize) -> usize {
    match sounds {
        0..=5 => 0,
        6 => 6,
        7 | 8 => 12,
        _ => 15,
    }
}

/// Whether the first and the last of several words sound like the two ends of a name themselves: a long
/// name takes in no short word beside it, `Visual Studio kapat` is no `Visual Studio Code`.
fn ends_fit(first: &[u8], last: &[u8], word: &[u8]) -> bool {
    let nearest = |heard: &[u8], end: fn(&[u8], usize) -> &[u8]| {
        (heard.len().saturating_sub(1).max(1)..=heard.len() + 1)
            .filter(|long| *long <= word.len())
            .map(|long| apart(heard, end(word, long)))
            .min()
            .unwrap_or(100)
    };
    let most = match last.len() {
        // A letter alone is no word: `Intel GIDI h`.
        0 | 1 => 100,
        2 | 3 => 10,
        _ => 22,
    };
    nearest(first, |word, long| &word[..long]) <= 35
        && nearest(last, |word, long| &word[word.len() - long..]) <= most
}

/// A piece of the text: what stands before and behind the letters is kept as it is.
struct Piece<'a> {
    before: &'a str,
    word: &'a str,
    behind: &'a str,
}

fn piece(text: &str) -> Piece<'_> {
    let letters = |c: char| c.is_alphanumeric();
    let from = text.find(letters).unwrap_or(text.len());
    let to = text
        .char_indices()
        .rfind(|(_, c)| letters(*c))
        .map_or(from, |(at, c)| at + c.len_utf8());
    Piece {
        before: &text[..from],
        word: &text[from..to],
        behind: &text[to..],
    }
}

const APOSTROPHES: [char; 4] = ['\'', '’', '‘', '`'];

/// Whether folded letters are a Turkish ending, made of what is left of [`ENDINGS`].
fn is_ending(letters: &str, parts: &[&[&str]]) -> bool {
    letters.is_empty()
        || parts.iter().enumerate().any(|(at, part)| {
            part.iter().any(|part| {
                letters
                    .strip_prefix(part)
                    .is_some_and(|rest| is_ending(rest, &parts[at + 1..]))
            })
        })
}

/// The ways to take an ending off a word that keep `least` letters of it: the word and the ending.
fn endings(word: &str, least: usize) -> Vec<(&str, &str)> {
    if let Some(at) = word.find(APOSTROPHES) {
        return vec![(&word[..at], word[at..].trim_start_matches(APOSTROPHES))];
    }
    let mut ways = vec![(word, "")];
    let long = word.chars().count();
    for (at, (from, _)) in word.char_indices().enumerate() {
        if at >= least && long - at <= 9 && is_ending(&fold(&word[from..]), &ENDINGS) {
            ways.push((&word[..from], &word[from..]));
        }
    }
    ways
}

struct Found<'a> {
    written: &'a str,
    ending: &'a str,
    words: usize,
    apart: usize,
    sounds: usize,
}

/// Whether a word is made of letters alone, but for an apostrophe or a hyphen: not a path or an address.
fn is_plain(word: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || c == '-' || APOSTROPHES.contains(&c);
    !word.is_empty() && word.chars().all(plain)
}

/// The word that the first of `pieces` begin with, if they sound like one.
fn begins<'a>(pieces: &[Piece<'a>], known: &[&'a [Word]]) -> Option<Found<'a>> {
    let mut best: Option<Found> = None;
    let mut before = Vec::new();
    for (at, last) in pieces.iter().take(MOST_WORDS).enumerate() {
        // A name does not go on behind a comma, nor over a word that has none of its own.
        if !is_plain(last.word) || (at > 0 && !last.before.is_empty()) {
            break;
        }
        // A little word stands between names, not in one: `IntelliJ ile aç`.
        if LITTLE.contains(&fold(last.word).as_str()) {
            break;
        }
        // Of a single word enough must stay to know it by.
        for (stem, ending) in endings(last.word, if at == 0 { 4 } else { 2 }) {
            let mut heard = before.clone();
            for letter in sounds(stem) {
                if heard.last() != Some(&letter) {
                    heard.push(letter);
                }
            }
            for word in known.iter().copied().flatten() {
                let long = word.sounds.len();
                // One word in pieces has to be nearer: the pieces are words too.
                let most = most_apart(long) / if at + 1 > word.said { 2 } else { 1 };
                let longer = heard.len().max(long);
                let least = heard.len().abs_diff(long) * FAINT * 100 / (OTHER * longer);
                if heard.is_empty() || least > most || differ(heard[0], word.sounds[0]) == OTHER {
                    continue;
                }
                let apart = apart(&heard, &word.sounds);
                let better = best.as_ref().is_none_or(|best| {
                    (long, best.apart, best.ending.len()) > (best.sounds, apart, ending.len())
                });
                // `pull requests` is right as it is, `Intelli J IDEA` is not.
                let right = || {
                    let plain = |text: &str| fold(text).replace([' ', '-'], "");
                    let written = plain(&word.written);
                    let said: String = pieces[..at].iter().map(|p| p.word).collect();
                    let in_pieces = at + 1 > word.written.split(' ').count()
                        && plain(&format!("{said}{stem}")) == written;
                    !in_pieces && plain(&format!("{said}{}", last.word)).starts_with(&written)
                };
                let fits =
                    || at == 0 || ends_fit(&sounds(pieces[0].word), &sounds(stem), &word.sounds);
                if apart <= most && better && !right() && fits() {
                    best = Some(Found {
                        written: &word.written,
                        ending,
                        words: at + 1,
                        apart,
                        sounds: long,
                    });
                }
            }
        }
        if !last.behind.is_empty() || last.word.contains(APOSTROPHES) {
            break;
        }
        for letter in sounds(last.word) {
            if before.last() != Some(&letter) {
                before.push(letter);
            }
        }
    }
    best
}

/// How the name of a program sounds to somebody who reads English, near enough.
fn as_read(name: &str) -> Vec<u8> {
    let mut name = fold(name);
    for (written, said) in [
        ("ph", "f"),
        ("th", "t"),
        ("sh", "s"),
        ("ch", "c"),
        ("ck", "k"),
        ("oo", "u"),
        ("ee", "i"),
        ("ca", "ka"),
        ("co", "ko"),
        ("cu", "ku"),
        ("cl", "kl"),
        ("cr", "kr"),
        ("ct", "kt"),
    ] {
        name = name.replace(written, said);
    }
    sounds(&name)
}

/// `text` with the words that were heard as something else written as they are spelled. `programs` are
/// the names of the programs that are here: they may be misheard too.
pub fn spell(text: &str, programs: &[String]) -> String {
    let here: Vec<Word> = programs
        .iter()
        .map(|name| Word {
            written: name.clone(),
            sounds: as_read(name),
            said: name.split_whitespace().count(),
        })
        // A short name is too much like other words when nobody wrote down how it sounds.
        .filter(|word| word.sounds.len() >= 7)
        .collect();
    let right = |word: &str| {
        let word = fold(word);
        let is = |written: &str| fold(written) == word;
        WORDS.iter().any(|(written, _)| is(written)) || programs.iter().any(|name| is(name))
    };
    let known = [KNOWN.as_slice(), here.as_slice()];
    let pieces: Vec<Piece> = text.split_whitespace().map(piece).collect();
    let mut spelled: Vec<String> = Vec::with_capacity(pieces.len());
    let mut at = 0;
    while at < pieces.len() {
        let first = &pieces[at];
        let as_heard = || format!("{}{}{}", first.before, first.word, first.behind);
        let folded = fold(first.word);
        let turkish = TURKISH.iter().any(|word| folded.starts_with(word));
        // A word that is right may still begin a name: `Google drayv`.
        let least = match endings(first.word, 3).iter().any(|(stem, _)| right(stem)) {
            true => 2,
            false => 1,
        };
        let found = begins(&pieces[at..], &known).filter(|found| {
            // `bu pul rikuest`: the name may begin a word later.
            let later = || begins(&pieces[at + 1..], &known);
            !turkish
                && found.words >= least
                && (found.words == 1
                    || later().is_none_or(|later| {
                        later.written != found.written || later.apart > found.apart
                    }))
        });
        let Some(found) = found else {
            spelled.push(as_heard());
            at += 1;
            continue;
        };
        let last = &pieces[at + found.words - 1];
        let mut written = found.written.to_owned();
        if first.word.starts_with(|c: char| c.is_uppercase()) {
            written[..1].make_ascii_uppercase();
        }
        let mark = if found.ending.is_empty() { "" } else { "'" };
        spelled.push(format!(
            "{}{written}{mark}{}{}",
            first.before, found.ending, last.behind
        ));
        at += found.words;
    }
    spelled.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(text: &str) -> String {
        spell(text, &["FortiClient".to_owned(), "Outlook".to_owned()])
    }

    #[test]
    fn a_word_that_was_heard_by_its_sound_is_written_as_it_is_spelled() {
        for (heard, written) in [
            (
                "Metirmost'u aç ve Birkan Kader'e mesaj at.",
                "Mattermost'u aç ve Birkan Kader'e mesaj at.",
            ),
            ("Matırmosta geç", "Mattermost'a geç"),
            ("Metir most'u aç", "Mattermost'u aç"),
            ("Alt lukku aç", "Outlook'u aç"),
            ("Autluk'ta yeni meyl yaz", "Outlook'ta yeni mail yaz"),
            ("Meyllerimi oku", "Mail'lerimi oku"),
            ("Skayptan ara", "Skype'tan ara"),
            ("Kromu aç, breyv’i kapat", "Chrome'u aç, Brave'i kapat"),
            ("Anriyel encin'i aç", "Unreal Engine'i aç"),
            ("Unreal encini aç", "Unreal Engine'i aç"),
            ("Google drayv'ı aç", "Google Drive'ı aç"),
            ("dizayn klasörünü aç", "design klasörünü aç"),
            ("Bu pul rikuesti aç", "Bu pull request'i aç"),
            ("Komit et ve puş et", "Commit et ve push et"),
            ("Vijual studyo kodu aç", "Visual Studio Code'u aç"),
            ("İntelicey aydia'yı aç", "IntelliJ IDEA'yı aç"),
            ("İntelicey idea'yı aç", "IntelliJ IDEA'yı aç"),
            ("İntelli J İdea'yı aç", "IntelliJ IDEA'yı aç"),
            ("Intel GIDI h", "IntelliJ IDEA"),
            ("Spidy geldi sana öğreteyim", "Skydive geldi sana öğreteyim"),
            ("Skaydayv'ı aç", "Skydive'ı aç"),
            ("Kiybordu aç", "Keyboard'u aç"),
            (
                "Bu fankşının adını değiştir",
                "Bu function'ın adını değiştir",
            ),
            ("Deytabeysi yedekle", "Database'i yedekle"),
            ("Merc konflikti çöz", "Merge conflict'i çöz"),
            ("Şu brençe geç", "Şu branch'e geç"),
            ("Şu brançı sil", "Şu branch'ı sil"),
            ("Apdeyt et ve ristart et", "Update et ve restart et"),
            ("Vindovs setingsi aç", "Windows settings'i aç"),
            ("Sörçe tıkla, taymlaynı aç", "Search'e tıkla, timeline'ı aç"),
            ("Gugıl krom'u aç", "Google Chrome'u aç"),
            // A program that is here and nobody wrote down the sound of.
            ("Fortiklaynt'ı aç", "FortiClient'ı aç"),
        ] {
            assert_eq!(spelled(heard), written, "{heard}");
        }
    }

    #[test]
    fn words_that_are_right_stay_as_they_are() {
        for text in [
            "Outlook'u aç",
            "Visual Studio Code'u aç",
            "Bu pull request nerede",
            "Açık pull requests listesi",
            "Not defterini aç ve merhaba yaz.",
            // Turkish words that are close to one of ours.
            "Komutu tekrarla",
            "Kitabı aç ve yanıtı oku",
            "Kurumun sayfasını aç",
            "Komitenin kararını oku",
            "Yeni testler yaz",
            "Son baytın değeri",
            "İşlek caddeyi ara",
            "Hava puslu, yer ıslak",
            "Bunu bildim, engeller kalktı",
            "Kule nerede",
            "Intel gidiyor, spiker geldi",
            "Photoshop o dosyayı açsın",
            "Eski eli göster",
            "Bu branşı seç",
            "Bilgini paylaş, beğendim",
            "Kategoriyi seç ve şekeri azalt",
            "Tatil sayfasını aç, konforu iyi",
            "Editörü ve otomasyonu başlat",
            "Hem ofis hem ev",
            "Siteyle ilgili bir metin ekle",
            // A name that ends before the next word.
            "Visual Studio kapat",
            "IntelliJ ile aç",
            "Unreal içinde aç",
            "Microsoft ara",
            "Git başa dön",
            "C:/Projeler/dizayn/krom.txt",
            "",
        ] {
            assert_eq!(spelled(text), text);
        }
    }

    #[test]
    fn every_word_is_found_by_its_own_sound() {
        for (written, said) in WORDS {
            for said in said.split('|') {
                assert_eq!(fold(&spell(said, &[])), fold(written), "{said}");
            }
        }
    }

    #[test]
    fn an_ending_has_its_parts_in_order() {
        for ending in ["", "lerimi", "nin", "umuzdan", "larda", "i"] {
            assert!(is_ending(ending, &ENDINGS), "{ending}");
        }
        for other in ["miler", "dalar", "x", "st"] {
            assert!(!is_ending(other, &ENDINGS), "{other}");
        }
    }
}
