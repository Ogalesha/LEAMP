//! Interface languages shown in the rail language select.
//!
//! Interface copy lives here; product names and technical details keep their original spelling.
//! Language codes persist in a plain text file so no new dependencies are needed. Persian and
//! Urdu wait until the text engine supports RTL/bidi layout.

use localweb_core::{Cache, Database, Profile, copy};
use std::{fs, path::Path};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// English.
    English,
    /// Italiano (default).
    #[default]
    Italiano,
    /// Shqip.
    Shqip,
    /// Español.
    Spanish,
    /// Français.
    French,
    /// Português.
    Portuguese,
    /// Русский.
    Russian,
    /// Polski.
    Polish,
    /// Українська.
    Ukrainian,
    /// Türkçe.
    Turkish,
    /// Ελληνικά.
    Greek,
    /// हिन्दी.
    Hindi,
    /// 简体中文.
    Chinese,
    /// Svenska.
    Swedish,
}

impl Lang {
    /// Every language in display order.
    #[rustfmt::skip]
    pub const ALL: [Self; 14] = [
        Self::Shqip, Self::English, Self::Spanish, Self::French, Self::Greek,
        Self::Hindi, Self::Italiano, Self::Polish, Self::Portuguese, Self::Russian,
        Self::Swedish, Self::Turkish, Self::Ukrainian, Self::Chinese,
    ];

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Italiano => "it",
            Self::Shqip => "sq",
            Self::Spanish => "es",
            Self::French => "fr",
            Self::Portuguese => "pt",
            Self::Russian => "ru",
            Self::Polish => "pl",
            Self::Ukrainian => "uk",
            Self::Turkish => "tr",
            Self::Greek => "el",
            Self::Hindi => "hi",
            Self::Chinese => "zh",
            Self::Swedish => "sv",
        }
    }

    /// Two-letter badge shown in the language selector.
    #[must_use]
    pub fn initials(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::Italiano => "IT",
            Self::Shqip => "SQ",
            Self::Spanish => "ES",
            Self::French => "FR",
            Self::Portuguese => "PT",
            Self::Russian => "RU",
            Self::Polish => "PL",
            Self::Ukrainian => "UK",
            Self::Turkish => "TR",
            Self::Greek => "EL",
            Self::Hindi => "HI",
            Self::Chinese => "ZH",
            Self::Swedish => "SV",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code.trim() {
            "en" => Self::English,
            "sq" => Self::Shqip,
            "es" => Self::Spanish,
            "fr" => Self::French,
            "pt" => Self::Portuguese,
            "ru" => Self::Russian,
            "pl" => Self::Polish,
            "uk" => Self::Ukrainian,
            "tr" => Self::Turkish,
            "el" => Self::Greek,
            "hi" => Self::Hindi,
            "zh" => Self::Chinese,
            "sv" => Self::Swedish,
            _ => Self::Italiano,
        }
    }

    fn settings_file(config: &Path) -> std::path::PathBuf {
        config.join("gui-language")
    }

    /// Loads the saved language, defaulting to Italian.
    #[must_use]
    pub fn load(config: &Path) -> Self {
        fs::read_to_string(Self::settings_file(config))
            .map(|code| Self::from_code(&code))
            .unwrap_or_default()
    }

    /// Persists the language choice; failures are ignored silently.
    pub fn save(self, config: &Path) {
        if let Some(parent) = Self::settings_file(config).parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(Self::settings_file(config), self.code());
    }

    // Navigation rail.

    pub fn setup_required(self) -> &'static str {
        if self == Self::English {
            "Setup required"
        } else {
            self.configure_localweb()
        }
    }

    pub fn setup_body(self) -> &'static str {
        match self {
            Self::English => "Set up Local Web to run your projects.",
            Self::Italiano => "Configura Local Web per avviare i progetti.",
            Self::Shqip => "Konfiguro Local Web për të nisur projektet.",
            Self::Spanish => "Configura Local Web para ejecutar tus proyectos.",
            Self::French => "Configurez Local Web pour lancer vos projets.",
            Self::Portuguese => "Configure o Local Web para executar os seus projetos.",
            Self::Russian => "Настройте Local Web, чтобы запускать проекты.",
            Self::Polish => "Skonfiguruj Local Web, aby uruchamiać projekty.",
            Self::Ukrainian => "Налаштуйте Local Web, щоб запускати проєкти.",
            Self::Turkish => "Projeleri çalıştırmak için Local Web’i kurun.",
            Self::Greek => "Ρυθμίστε το Local Web για να εκτελέσετε έργα.",
            Self::Hindi => "प्रोजेक्ट चलाने के लिए Local Web सेट अप करें।",
            Self::Chinese => "设置 Local Web 以运行项目。",
            Self::Swedish => "Konfigurera Local Web för att köra projekt.",
        }
    }

    pub fn projects_offline(self) -> &'static str {
        match self {
            Self::English => "Projects appear when Local Web is running.",
            Self::Italiano => "I progetti compaiono quando Local Web è avviato.",
            Self::Shqip => "Projektet shfaqen kur Local Web është aktiv.",
            Self::Spanish => "Los proyectos aparecen cuando Local Web está en ejecución.",
            Self::French => "Les projets apparaissent lorsque Local Web fonctionne.",
            Self::Portuguese => "Os projetos aparecem quando o Local Web está em execução.",
            Self::Russian => "Проекты появятся после запуска Local Web.",
            Self::Polish => "Projekty pojawią się po uruchomieniu Local Web.",
            Self::Ukrainian => "Проєкти з’являться після запуску Local Web.",
            Self::Turkish => "Projeler Local Web çalışırken görünür.",
            Self::Greek => "Τα έργα εμφανίζονται όταν εκτελείται το Local Web.",
            Self::Hindi => "Local Web चलने पर प्रोजेक्ट दिखाई देंगे।",
            Self::Chinese => "运行 Local Web 后将显示项目。",
            Self::Swedish => "Projekt visas när Local Web körs.",
        }
    }

    pub fn nav_dashboard(self) -> &'static str {
        match self {
            Self::English => "Overview",
            Self::Italiano => "Panoramica",
            Self::Shqip => "Përmbledhje",
            Self::Spanish => "Resumen",
            Self::French => "Aperçu",
            Self::Portuguese => "Visão geral",
            Self::Russian => "Обзор",
            Self::Polish => "Przegląd",
            Self::Ukrainian => "Огляд",
            Self::Turkish => "Genel bakış",
            Self::Greek => "Επισκόπηση",
            Self::Hindi => "अवलोकन",
            Self::Chinese => "概览",
            Self::Swedish => "Översikt",
        }
    }

    pub fn nav_projects(self) -> &'static str {
        match self {
            Self::English => "Projects",
            Self::Italiano => "Progetti",
            Self::Shqip => "Projektet",
            Self::Spanish => "Proyectos",
            Self::French => "Projets",
            Self::Portuguese => "Projetos",
            Self::Russian => "Проекты",
            Self::Polish => "Projekty",
            Self::Ukrainian => "Проєкти",
            Self::Turkish => "Projeler",
            Self::Greek => "Έργα",
            Self::Hindi => "प्रोजेक्ट",
            Self::Chinese => "项目",
            Self::Swedish => "Projekt",
        }
    }

    pub fn nav_settings(self) -> &'static str {
        match self {
            Self::English => "Settings",
            Self::Italiano => "Impostazioni",
            Self::Shqip => "Cilësimet",
            Self::Spanish => "Ajustes",
            Self::French => "Paramètres",
            Self::Portuguese => "Definições",
            Self::Russian => "Настройки",
            Self::Polish => "Ustawienia",
            Self::Ukrainian => "Налаштування",
            Self::Turkish => "Ayarlar",
            Self::Greek => "Ρυθμίσεις",
            Self::Hindi => "सेटिंग्स",
            Self::Chinese => "设置",
            Self::Swedish => "Inställningar",
        }
    }

    pub fn nav_add(self) -> &'static str {
        match self {
            Self::English => "Add project",
            Self::Italiano => "Aggiungi progetto",
            Self::Shqip => "Shto projekt",
            Self::Spanish => "Añadir proyecto",
            Self::French => "Ajouter un projet",
            Self::Portuguese => "Adicionar projeto",
            Self::Russian => "Добавить проект",
            Self::Polish => "Dodaj projekt",
            Self::Ukrainian => "Додати проєкт",
            Self::Turkish => "Proje ekle",
            Self::Greek => "Προσθήκη έργου",
            Self::Hindi => "प्रोजेक्ट जोड़ें",
            Self::Chinese => "添加项目",
            Self::Swedish => "Lägg till projekt",
        }
    }

    pub fn nav_close_note(self) -> &'static str {
        match self {
            Self::English => "Closing the window keeps projects running.",
            Self::Italiano => "Chiudendo questa finestra i siti restano attivi.",
            Self::Shqip => "Mbyllja e kësaj dritareje i lë faqet aktive.",
            Self::Spanish => "Cerrar esta ventana mantiene los sitios activos.",
            Self::French => "Fermer cette fenêtre laisse les sites en marche.",
            Self::Portuguese => "Fechar esta janela mantém os sites a funcionar.",
            Self::Russian => "Закрытие окна не останавливает сайты.",
            Self::Polish => "Zamknięcie okna nie zatrzymuje stron.",
            Self::Ukrainian => "Закриття вікна не зупиняє сайти.",
            Self::Turkish => "Bu pencereyi kapatmak siteleri çalışır durumda bırakır.",
            Self::Greek => "Το κλείσιμο του παραθύρου αφήνει τους ιστότοπους σε λειτουργία.",
            Self::Hindi => "यह विंडो बंद करने पर साइटें चलती रहती हैं।",
            Self::Chinese => "关闭此窗口不会停止站点。",
            Self::Swedish => "Att stänga fönstret låter webbplatserna köra vidare.",
        }
    }

    pub fn nav_running(self) -> &'static str {
        match self {
            Self::English => copy::RUNNING,
            Self::Italiano => "Local Web connesso",
            Self::Shqip => "Local Web i lidhur",
            Self::Spanish => "Local Web conectado",
            Self::French => "Local Web connecté",
            Self::Portuguese => "Local Web ligado",
            Self::Russian => "Local Web подключён",
            Self::Polish => "Local Web połączony",
            Self::Ukrainian => "Local Web під'єднано",
            Self::Turkish => "Local Web bağlı",
            Self::Greek => "Local Web συνδεδεμένο",
            Self::Hindi => "Local Web जुड़ा है",
            Self::Chinese => "Local Web 已连接",
            Self::Swedish => "Local Web ansluten",
        }
    }

    pub fn nav_stopped(self) -> &'static str {
        match self {
            Self::English => copy::STOPPED,
            Self::Italiano => "Local Web fermo",
            Self::Shqip => "Local Web i ndaluar",
            Self::Spanish => "Local Web detenido",
            Self::French => "Local Web arrêté",
            Self::Portuguese => "Local Web parado",
            Self::Russian => "Local Web остановлен",
            Self::Polish => "Local Web zatrzymany",
            Self::Ukrainian => "Local Web зупинено",
            Self::Turkish => "Local Web durduruldu",
            Self::Greek => "Local Web σταματημένο",
            Self::Hindi => "Local Web बंद है",
            Self::Chinese => "Local Web 已停止",
            Self::Swedish => "Local Web stoppat",
        }
    }

    // Global actions.

    pub fn stop_localweb(self) -> &'static str {
        match self {
            Self::English => "Stop Local Web",
            Self::Italiano => "Ferma Local Web",
            Self::Shqip => "Ndalo Local Web",
            Self::Spanish => "Detener Local Web",
            Self::French => "Arrêter Local Web",
            Self::Portuguese => "Parar o Local Web",
            Self::Russian => "Остановить Local Web",
            Self::Polish => "Zatrzymaj Local Web",
            Self::Ukrainian => "Зупинити Local Web",
            Self::Turkish => "Local Web'i durdur",
            Self::Greek => "Διακοπή Local Web",
            Self::Hindi => "Local Web बंद करें",
            Self::Chinese => "停止 Local Web",
            Self::Swedish => "Stoppa Local Web",
        }
    }

    pub fn op_stopping(self) -> &'static str {
        match self {
            Self::English => "Stopping…",
            Self::Italiano => "Arresto in corso…",
            Self::Shqip => "Duke u ndaluar…",
            Self::Spanish => "Deteniendo…",
            Self::French => "Arrêt en cours…",
            Self::Portuguese => "A parar…",
            Self::Russian => "Остановка…",
            Self::Polish => "Zatrzymywanie…",
            Self::Ukrainian => "Зупинення…",
            Self::Turkish => "Durduruluyor…",
            Self::Greek => "Διακοπή…",
            Self::Hindi => "बंद हो रहा है…",
            Self::Chinese => "正在停止…",
            Self::Swedish => "Stoppar…",
        }
    }

    pub fn op_setup(self) -> &'static str {
        match self {
            Self::English => "Setting up…",
            Self::Italiano => "Configurazione in corso…",
            Self::Shqip => "Duke u konfiguruar…",
            Self::Spanish => "Configurando…",
            Self::French => "Configuration…",
            Self::Portuguese => "A configurar…",
            Self::Russian => "Настройка…",
            Self::Polish => "Konfigurowanie…",
            Self::Ukrainian => "Налаштування…",
            Self::Turkish => "Ayarlanıyor…",
            Self::Greek => "Ρύθμιση…",
            Self::Hindi => "सेट अप हो रहा है…",
            Self::Chinese => "正在设置…",
            Self::Swedish => "Ställer in…",
        }
    }

    pub fn op_starting(self) -> &'static str {
        match self {
            Self::English => "Starting…",
            Self::Italiano => "Avvio in corso…",
            Self::Shqip => "Duke u nisur…",
            Self::Spanish => "Iniciando…",
            Self::French => "Démarrage…",
            Self::Portuguese => "A iniciar…",
            Self::Russian | Self::Ukrainian => "Запуск…",
            Self::Polish => "Uruchamianie…",
            Self::Turkish => "Başlatılıyor…",
            Self::Greek => "Εκκίνηση…",
            Self::Hindi => "शुरू हो रहा है…",
            Self::Chinese => "正在启动…",
            Self::Swedish => "Startar…",
        }
    }

    pub fn start_localweb(self) -> &'static str {
        match self {
            Self::English => "Start Local Web",
            Self::Italiano => "Avvia Local Web",
            Self::Shqip => "Nis Local Web",
            Self::Spanish => "Iniciar Local Web",
            Self::French => "Démarrer Local Web",
            Self::Portuguese => "Iniciar o Local Web",
            Self::Russian => "Запустить Local Web",
            Self::Polish => "Uruchom Local Web",
            Self::Ukrainian => "Запустити Local Web",
            Self::Turkish => "Local Web'i başlat",
            Self::Greek => "Εκκίνηση Local Web",
            Self::Hindi => "Local Web शुरू करें",
            Self::Chinese => "启动 Local Web",
            Self::Swedish => "Starta Local Web",
        }
    }

    pub fn configure_localweb(self) -> &'static str {
        match self {
            Self::English => "Set up Local Web",
            Self::Italiano => "Configura Local Web",
            Self::Shqip => "Konfiguro Local Web",
            Self::Spanish => "Configurar Local Web",
            Self::French => "Configurer Local Web",
            Self::Portuguese => "Configurar o Local Web",
            Self::Russian => "Настроить Local Web",
            Self::Polish => "Skonfiguruj Local Web",
            Self::Ukrainian => "Налаштувати Local Web",
            Self::Turkish => "Local Web'i ayarla",
            Self::Greek => "Ρύθμιση Local Web",
            Self::Hindi => "Local Web सेट अप करें",
            Self::Chinese => "设置 Local Web",
            Self::Swedish => "Ställ in Local Web",
        }
    }

    // Dashboard.

    pub fn dash_title(self) -> &'static str {
        self.nav_dashboard()
    }

    pub fn ca_callout_title(self) -> &'static str {
        match self {
            Self::English => "Local HTTPS",
            Self::Italiano => "HTTPS richiede ancora un passaggio",
            Self::Shqip => "HTTPS kërkon ende një hap",
            Self::Spanish => "HTTPS requiere un paso más",
            Self::French => "HTTPS nécessite une étape de plus",
            Self::Portuguese => "O HTTPS precisa de mais um passo",
            Self::Russian => "Для HTTPS нужен ещё один шаг",
            Self::Polish => "HTTPS wymaga jeszcze jednego kroku",
            Self::Ukrainian => "Для HTTPS потрібен ще один крок",
            Self::Turkish => "HTTPS için bir adım daha gerekli",
            Self::Greek => "Το HTTPS χρειάζεται ένα ακόμη βήμα",
            Self::Hindi => "HTTPS के लिए एक और चरण चाहिए",
            Self::Chinese => "HTTPS 还差一步",
            Self::Swedish => "HTTPS behöver ett steg till",
        }
    }

    pub fn ca_callout_body(self) -> &'static str {
        match self {
            Self::English => {
                "Trust Local Web's certificate for HTTPS. Your system may ask for permission."
            }
            Self::Italiano => {
                "Rendi attendibile il certificato di sviluppo Local Web. Il sistema può chiedere l'autorizzazione."
            }
            Self::Shqip => {
                "Beso certifikatën e zhvillimit Local Web. Sistemi mund të kërkojë autorizim."
            }
            Self::Spanish => {
                "Confía en el certificado de desarrollo de Local Web. Tu sistema puede pedir autorización."
            }
            Self::French => {
                "Faites confiance au certificat de développement Local Web. Votre système peut demander une autorisation."
            }
            Self::Portuguese => {
                "Confie no certificado de desenvolvimento do Local Web. O sistema pode pedir autorização."
            }
            Self::Russian => {
                "Доверьтесь сертификату разработки Local Web. Система может запросить авторизацию."
            }
            Self::Polish => {
                "Zaufaj certyfikatowi deweloperskiemu Local Web. System może poprosić o autoryzację."
            }
            Self::Ukrainian => {
                "Довіртеся сертифікату розробки Local Web. Система може попросити авторизацію."
            }
            Self::Turkish => {
                "Local Web geliştirme sertifikasına güvenin. Sistem yetkilendirme isteyebilir."
            }
            Self::Greek => {
                "Εμπιστευτείτε το πιστοποιητικό ανάπτυξης του Local Web. Το σύστημα μπορεί να ζητήσει εξουσιοδότηση."
            }
            Self::Hindi => "Local Web विकास प्रमाणपत्र पर भरोसा करें। सिस्टम अनुमति माँग सकता है।",
            Self::Chinese => "信任 Local Web 开发证书。系统可能会请求授权。",
            Self::Swedish => {
                "Lita på Local Webs utvecklingscertifikat. Systemet kan begära behörighet."
            }
        }
    }

    pub fn ca_invalid_title(self) -> &'static str {
        match self {
            Self::English => "Local HTTPS needs repair",
            Self::Italiano => "HTTPS locale da riparare",
            Self::Shqip => "HTTPS lokale ka nevojë për riparim",
            Self::Spanish => "HTTPS local necesita reparación",
            Self::French => "HTTPS local à réparer",
            Self::Portuguese => "HTTPS local precisa de reparo",
            Self::Russian => "Локальный HTTPS требует восстановления",
            Self::Polish => "Lokalny HTTPS wymaga naprawy",
            Self::Ukrainian => "Локальний HTTPS потребує відновлення",
            Self::Turkish => "Yerel HTTPS onarım gerektiriyor",
            Self::Greek => "Το τοπικό HTTPS χρειάζεται επισκευή",
            Self::Hindi => "स्थानीय HTTPS को मरम्मत चाहिए",
            Self::Chinese => "本地 HTTPS 需要修复",
            Self::Swedish => "Lokal HTTPS behöver repareras",
        }
    }

    pub fn ca_invalid_body(self) -> &'static str {
        match self {
            Self::English => {
                "The certificate files are incomplete or don't match. Remove them with `localweb ca remove` and install the certificate again."
            }
            Self::Italiano => {
                "I file del certificato sono incompleti o non corrispondono. Rimuovili con `localweb ca remove` e installa di nuovo il certificato."
            }
            Self::Shqip => {
                "Skedarët e certifikatës janë të paplotë ose nuk përputhen. Hiqi me `localweb ca remove` dhe instalo përsëri certifikatën."
            }
            Self::Spanish => {
                "Los archivos del certificado están incompletos o no coinciden. Elimínalos con `localweb ca remove` e instala el certificado de nuevo."
            }
            Self::French => {
                "Les fichiers du certificat sont incomplets ou ne correspondent pas. Supprimez-les avec `localweb ca remove` et réinstallez le certificat."
            }
            Self::Portuguese => {
                "Os arquivos do certificado estão incompletos ou não correspondem. Remova-os com `localweb ca remove` e instale o certificado novamente."
            }
            Self::Russian => {
                "Файлы сертификата неполные или не совпадают. Удалите их с помощью `localweb ca remove` и установите сертификат заново."
            }
            Self::Polish => {
                "Pliki certyfikatu są niekompletne lub nie pasują. Usuń je poleceniem `localweb ca remove` i zainstaluj certyfikat ponownie."
            }
            Self::Ukrainian => {
                "Файли сертифіката неповні або не збігаються. Видаліть їх за допомогою `localweb ca remove` і встановіть сертифікат знову."
            }
            Self::Turkish => {
                "Sertifika dosyaları eksik veya eşleşmiyor. `localweb ca remove` ile kaldırıp sertifikayı yeniden yükleyin."
            }
            Self::Greek => {
                "Τα αρχεία του πιστοποιητικού είναι ελλιπή ή δεν ταιριάζουν. Αφαιρέστε τα με `localweb ca remove` και εγκαταστήστε ξανά το πιστοποιητικό."
            }
            Self::Hindi => {
                "प्रमाणपत्र फ़ाइलें अधूरी हैं या मेल नहीं खातीं। उन्हें `localweb ca remove` से हटाएँ और प्रमाणपत्र फिर से इंस्टॉल करें।"
            }
            Self::Chinese => {
                "证书文件不完整或不匹配。请使用 `localweb ca remove` 删除它们，然后重新安装证书。"
            }
            Self::Swedish => {
                "Certifikatfilerna är ofullständiga eller matchar inte. Ta bort dem med `localweb ca remove` och installera certifikatet igen."
            }
        }
    }

    pub fn install_ca(self) -> &'static str {
        match self {
            Self::English => "Trust certificate",
            Self::Italiano => "Installa CA",
            Self::Shqip => "Instalo CA",
            Self::Spanish => "Instalar CA",
            Self::French => "Installer l'AC",
            Self::Portuguese => "Instalar a CA",
            Self::Russian => "Установить CA",
            Self::Polish => "Zainstaluj CA",
            Self::Ukrainian => "Встановити CA",
            Self::Turkish => "CA'yı yükle",
            Self::Greek => "Εγκατάσταση CA",
            Self::Hindi => "CA इंस्टॉल करें",
            Self::Chinese => "安装 CA",
            Self::Swedish => "Installera CA",
        }
    }

    // Environment overview.

    pub fn env_on(self) -> &'static str {
        match self {
            Self::English => "Local Web running",
            Self::Italiano => "Ambiente operativo",
            Self::Shqip => "Mjedisi gati",
            Self::Spanish => "Entorno listo",
            Self::French => "Environnement prêt",
            Self::Portuguese => "Ambiente pronto",
            Self::Russian => "Среда готова",
            Self::Polish => "Środowisko gotowe",
            Self::Ukrainian => "Середовище готове",
            Self::Turkish => "Ortam hazır",
            Self::Greek => "Το περιβάλλον είναι έτοιμο",
            Self::Hindi => "परिवेश तैयार है",
            Self::Chinese => "环境已就绪",
            Self::Swedish => "Miljön är redo",
        }
    }

    pub fn env_off(self) -> &'static str {
        match self {
            Self::English => copy::LOCALWEB_STOPPED,
            Self::Italiano => "Ambiente fermo",
            Self::Shqip => "Mjedisi i ndaluar",
            Self::Spanish => "Entorno detenido",
            Self::French => "Environnement arrêté",
            Self::Portuguese => "Ambiente parado",
            Self::Russian => "Среда остановлена",
            Self::Polish => "Środowisko zatrzymane",
            Self::Ukrainian => "Середовище зупинено",
            Self::Turkish => "Ortam durduruldu",
            Self::Greek => "Το περιβάλλον είναι σταματημένο",
            Self::Hindi => "परिवेश बंद है",
            Self::Chinese => "环境已停止",
            Self::Swedish => "Miljön är stoppad",
        }
    }

    pub fn env_on_body(self) -> &'static str {
        match self {
            Self::English => "Start a project to open its local site.",
            Self::Italiano => {
                "Local Web è connesso; le porte HTTP dirette sono pronte. HTTPS è disponibile quando il gateway occupa la porta 443."
            }
            Self::Shqip => {
                "Local Web është i lidhur; portat e drejtpërdrejta HTTP janë gati. HTTPS është i disponueshëm kur gateway zë portën 443."
            }
            Self::Spanish => {
                "Local Web está conectado; los puertos HTTP directos están listos. HTTPS está disponible cuando el gateway ocupa el puerto 443."
            }
            Self::French => {
                "Local Web est connecté ; les ports HTTP directs sont prêts. HTTPS est disponible lorsque le gateway occupe le port 443."
            }
            Self::Portuguese => {
                "O Local Web está ligado; as portas HTTP diretas estão prontas. HTTPS está disponível quando o gateway ocupa a porta 443."
            }
            Self::Russian => {
                "Local Web подключён; прямые порты HTTP готовы. HTTPS доступен, когда gateway занимает порт 443."
            }
            Self::Polish => {
                "Local Web jest połączony; bezpośrednie porty HTTP są gotowe. HTTPS działa, gdy gateway zajmuje port 443."
            }
            Self::Ukrainian => {
                "Local Web під'єднано; прямі порти HTTP готові. HTTPS доступний, коли gateway займає порт 443."
            }
            Self::Turkish => {
                "Local Web bağlı; doğrudan HTTP portları hazır. Gateway 443 portunu kullandığında HTTPS kullanılabilir."
            }
            Self::Greek => {
                "Το Local Web είναι συνδεδεμένο· οι απευθείας θύρες HTTP είναι έτοιμες. Το HTTPS είναι διαθέσιμο όταν το gateway καταλαμβάνει τη θύρα 443."
            }
            Self::Hindi => {
                "Local Web जुड़ा है; सीधे HTTP पोर्ट तैयार हैं। जब gateway पोर्ट 443 पर होता है तब HTTPS उपलब्ध होता है।"
            }
            Self::Chinese => {
                "Local Web 已连接；直接 HTTP 端口已就绪。当 gateway 占用 443 端口时可用 HTTPS。"
            }
            Self::Swedish => {
                "Local Web är anslutet; direkta HTTP-portar är redo. HTTPS är tillgängligt när gatewayen använder port 443."
            }
        }
    }

    pub fn env_off_body(self) -> &'static str {
        match self {
            Self::English => "Start Local Web to run your projects.",
            Self::Italiano => "Avvia Local Web per rendere disponibili i progetti.",
            Self::Shqip => "Nis Local Web për t'i bërë projektet të disponueshme.",
            Self::Spanish => "Inicia Local Web para que los proyectos estén disponibles.",
            Self::French => "Démarrez Local Web pour rendre les projets disponibles.",
            Self::Portuguese => "Inicie o Local Web para disponibilizar os projetos.",
            Self::Russian => "Запустите Local Web, чтобы проекты стали доступны.",
            Self::Polish => "Uruchom Local Web, aby projekty były dostępne.",
            Self::Ukrainian => "Запустіть Local Web, щоб проєкти стали доступними.",
            Self::Turkish => "Projelerin kullanılabilir olması için Local Web'i başlatın.",
            Self::Greek => "Εκκινήστε το Local Web για να γίνουν διαθέσιμα τα έργα.",
            Self::Hindi => "प्रोजेक्ट उपलब्ध कराने के लिए Local Web शुरू करें।",
            Self::Chinese => "启动 Local Web 即可提供项目访问。",
            Self::Swedish => "Starta Local Web för att göra projekten tillgängliga.",
        }
    }

    pub fn projects_summary(self, active: usize, total: usize) -> String {
        match self {
            Self::English => format!("{active} of {total} running"),
            Self::Italiano => format!("{active} attivi su {total}"),
            Self::Shqip => format!("{active} aktive nga {total}"),
            Self::Spanish => format!("{active} de {total} activos"),
            Self::French => format!("{active} sur {total} actifs"),
            Self::Portuguese => format!("{active} de {total} ativos"),
            Self::Russian => format!("{active} из {total} активны"),
            Self::Polish => format!("{active} z {total} aktywnych"),
            Self::Ukrainian => format!("{active} з {total} активні"),
            Self::Turkish => format!("{total} projeden {active} etkin"),
            Self::Greek => format!("{active} από {total} ενεργά"),
            Self::Hindi => format!("{total} में से {active} सक्रिय"),
            Self::Chinese => format!("{total} 个中 {active} 个活跃"),
            Self::Swedish => format!("{active} av {total} aktiva"),
        }
    }

    // Projects view.

    pub fn projects_title(self) -> &'static str {
        self.nav_projects()
    }

    pub fn stopped_title(self) -> &'static str {
        match self {
            Self::English => copy::LOCALWEB_STOPPED,
            Self::Italiano => "Local Web è fermo",
            Self::Shqip => "Local Web është i ndaluar",
            Self::Spanish => "Local Web está detenido",
            Self::French => "Local Web est arrêté",
            Self::Portuguese => "O Local Web está parado",
            Self::Russian => "Local Web остановлен",
            Self::Polish => "Local Web jest zatrzymany",
            Self::Ukrainian => "Local Web зупинено",
            Self::Turkish => "Local Web durduruldu",
            Self::Greek => "Το Local Web είναι σταματημένο",
            Self::Hindi => "Local Web बंद है",
            Self::Chinese => "Local Web 已停止",
            Self::Swedish => "Local Web är stoppat",
        }
    }

    pub fn stopped_body(self) -> &'static str {
        match self {
            Self::English => "Start Local Web to manage projects, or refresh to check again.",
            Self::Italiano => {
                "Connettiti a Local Web per gestire i progetti. Avvialo o aggiorna lo stato."
            }
            Self::Shqip => {
                "Lidhu me Local Web për të menaxhuar projektet. Nise ose rifresko statusin."
            }
            Self::Spanish => {
                "Conéctate a Local Web para gestionar los proyectos. Inícialo o actualiza el estado."
            }
            Self::French => {
                "Connectez-vous à Local Web pour gérer les projets. Démarrez-le ou actualisez l'état."
            }
            Self::Portuguese => {
                "Ligue-se ao Local Web para gerir os projetos. Inicie-o ou atualize o estado."
            }
            Self::Russian => {
                "Подключитесь к Local Web для управления проектами. Запустите его или обновите состояние."
            }
            Self::Polish => {
                "Połącz się z Local Web, aby zarządzać projektami. Uruchom go lub odśwież stan."
            }
            Self::Ukrainian => {
                "Під'єднайтеся до Local Web, щоб керувати проєктами. Запустіть його або оновіть стан."
            }
            Self::Turkish => {
                "Projeleri yönetmek için Local Web'e bağlanın. Başlatın veya durumu yenileyin."
            }
            Self::Greek => {
                "Συνδεθείτε στο Local Web για να διαχειριστείτε τα έργα. Εκκινήστε το ή ανανεώστε την κατάσταση."
            }
            Self::Hindi => "प्रोजेक्ट प्रबंधित करने के लिए Local Web से जुड़ें। इसे शुरू करें या स्थिति रीफ़्रेश करें।",
            Self::Chinese => "连接 Local Web 以管理项目。启动它或刷新状态。",
            Self::Swedish => {
                "Anslut till Local Web för att hantera projekt. Starta det eller uppdatera statusen."
            }
        }
    }

    pub fn stopped_add_body(self) -> &'static str {
        match self {
            Self::English => "Adding a project starts Local Web.",
            Self::Italiano => "Local Web si avvia automaticamente quando crei il progetto.",
            Self::Shqip => "Local Web niset automatikisht kur krijon projektin.",
            Self::Spanish => "Local Web se inicia automáticamente al crear el proyecto.",
            Self::French => "Local Web démarre automatiquement lorsque vous créez le projet.",
            Self::Portuguese => "O Local Web inicia automaticamente quando cria o projeto.",
            Self::Russian => "Local Web запускается автоматически при создании проекта.",
            Self::Polish => "Local Web uruchamia się automatycznie po utworzeniu projektu.",
            Self::Ukrainian => "Local Web запускається автоматично під час створення проєкту.",
            Self::Turkish => "Local Web, projeyi oluşturduğunuzda otomatik olarak başlar.",
            Self::Greek => "Το Local Web ξεκινά αυτόματα όταν δημιουργείτε το έργο.",
            Self::Hindi => "प्रोजेक्ट बनाते ही Local Web अपने आप शुरू हो जाता है।",
            Self::Chinese => "创建项目时 Local Web 会自动启动。",
            Self::Swedish => "Local Web startar automatiskt när du skapar projektet.",
        }
    }

    pub fn search_hint(self) -> &'static str {
        match self {
            Self::English => "Search name, domain or path",
            Self::Italiano => "Cerca per nome, dominio o percorso",
            Self::Shqip => "Kërko sipas emrit, domain-it ose shtegut",
            Self::Spanish => "Buscar por nombre, dominio o ruta",
            Self::French => "Rechercher par nom, domaine ou chemin",
            Self::Portuguese => "Pesquisar por nome, domínio ou caminho",
            Self::Russian => "Поиск по имени, домену или пути",
            Self::Polish => "Szukaj po nazwie, domenie lub ścieżce",
            Self::Ukrainian => "Пошук за назвою, доменом або шляхом",
            Self::Turkish => "Ada, alan adı veya yola göre ara",
            Self::Greek => "Αναζήτηση με όνομα, τομέα ή διαδρομή",
            Self::Hindi => "नाम, डोमेन या पथ से खोजें",
            Self::Chinese => "按名称、域名或路径搜索",
            Self::Swedish => "Sök på namn, domän eller sökväg",
        }
    }

    pub fn col_project(self) -> &'static str {
        match self {
            Self::English => "Project",
            Self::Italiano => "Progetto",
            Self::Shqip => "Projekti",
            Self::Spanish => "Proyecto",
            Self::French => "Projet",
            Self::Portuguese => "Projeto",
            Self::Russian => "Проект",
            Self::Polish | Self::Swedish => "Projekt",
            Self::Ukrainian => "Проєкт",
            Self::Turkish => "Proje",
            Self::Greek => "Έργο",
            Self::Hindi => "प्रोजेक्ट",
            Self::Chinese => "项目",
        }
    }

    pub fn col_domain(self) -> &'static str {
        match self {
            Self::English => "Domain and path",
            Self::Italiano => "Dominio e percorso",
            Self::Shqip => "Domain-i dhe shtegu",
            Self::Spanish => "Dominio y ruta",
            Self::French => "Domaine et chemin",
            Self::Portuguese => "Domínio e caminho",
            Self::Russian => "Домен и путь",
            Self::Polish => "Domena i ścieżka",
            Self::Ukrainian => "Домен і шлях",
            Self::Turkish => "Alan adı ve yol",
            Self::Greek => "Τομέας και διαδρομή",
            Self::Hindi => "डोमेन और पथ",
            Self::Chinese => "域名和路径",
            Self::Swedish => "Domän och sökväg",
        }
    }

    pub fn col_services(self) -> &'static str {
        match self {
            Self::English | Self::French => "Services",
            Self::Italiano => "Servizi",
            Self::Shqip => "Shërbimet",
            Self::Spanish => "Servicios",
            Self::Portuguese => "Serviços",
            Self::Russian => "Сервисы",
            Self::Polish => "Usługi",
            Self::Ukrainian => "Сервіси",
            Self::Turkish => "Servisler",
            Self::Greek => "Υπηρεσίες",
            Self::Hindi => "सेवाएँ",
            Self::Chinese => "服务",
            Self::Swedish => "Tjänster",
        }
    }

    pub fn col_state(self) -> &'static str {
        match self {
            Self::English | Self::Swedish => "Status",
            Self::Italiano => "Stato",
            Self::Shqip => "Statusi",
            Self::Spanish | Self::Portuguese => "Estado",
            Self::French => "État",
            Self::Russian => "Состояние",
            Self::Polish => "Stan",
            Self::Ukrainian => "Стан",
            Self::Turkish => "Durum",
            Self::Greek => "Κατάσταση",
            Self::Hindi => "स्थिति",
            Self::Chinese => "状态",
        }
    }

    pub fn col_actions(self) -> &'static str {
        match self {
            Self::English | Self::French => "Actions",
            Self::Italiano => "Azioni",
            Self::Shqip => "Veprimet",
            Self::Spanish => "Acciones",
            Self::Portuguese => "Ações",
            Self::Russian => "Действия",
            Self::Polish => "Akcje",
            Self::Ukrainian => "Дії",
            Self::Turkish => "Eylemler",
            Self::Greek => "Ενέργειες",
            Self::Hindi => "क्रियाएँ",
            Self::Chinese => "操作",
            Self::Swedish => "Åtgärder",
        }
    }

    pub fn empty_title(self) -> &'static str {
        match self {
            Self::English => "No projects yet",
            Self::Italiano => "Nessun progetto configurato",
            Self::Shqip => "Ende asnjë projekt",
            Self::Spanish => "Aún no hay proyectos",
            Self::French => "Aucun projet pour l'instant",
            Self::Portuguese => "Ainda não há projetos",
            Self::Russian => "Проектов пока нет",
            Self::Polish => "Brak projektów",
            Self::Ukrainian => "Проєктів ще немає",
            Self::Turkish => "Henüz proje yok",
            Self::Greek => "Δεν υπάρχουν έργα ακόμη",
            Self::Hindi => "अभी कोई प्रोजेक्ट नहीं",
            Self::Chinese => "还没有项目",
            Self::Swedish => "Inga projekt ännu",
        }
    }

    pub fn empty_online(self) -> &'static str {
        match self {
            Self::English => "Add a source folder.",
            Self::Italiano => "Aggiungi una cartella di codice sorgente per iniziare.",
            Self::Shqip => "Shto një dosje burimore për të filluar.",
            Self::Spanish => "Añade una carpeta de código fuente para empezar.",
            Self::French => "Ajoutez un dossier de code source pour commencer.",
            Self::Portuguese => "Adicione uma pasta de código-fonte para começar.",
            Self::Russian => "Добавьте папку с исходным кодом, чтобы начать.",
            Self::Polish => "Dodaj folder z kodem źródłowym, aby zacząć.",
            Self::Ukrainian => "Додайте теку з вихідним кодом, щоб почати.",
            Self::Turkish => "Başlamak için bir kaynak kod klasörü ekleyin.",
            Self::Greek => "Προσθέστε έναν φάκελο πηγαίου κώδικα για να ξεκινήσετε.",
            Self::Hindi => "शुरू करने के लिए स्रोत कोड फ़ोल्डर जोड़ें।",
            Self::Chinese => "添加源代码文件夹即可开始。",
            Self::Swedish => "Lägg till en källkodsmapp för att komma igång.",
        }
    }

    pub fn empty_offline(self) -> &'static str {
        match self {
            Self::English => "Add a project to start Local Web.",
            Self::Italiano => "Aggiungi il primo progetto: Local Web si avvia automaticamente.",
            Self::Shqip => "Shto projektin e parë; Local Web niset automatikisht.",
            Self::Spanish => "Añade el primer proyecto; Local Web se inicia automáticamente.",
            Self::French => "Ajoutez le premier projet ; Local Web démarre automatiquement.",
            Self::Portuguese => "Adicione o primeiro projeto; o Local Web inicia automaticamente.",
            Self::Russian => "Добавьте первый проект — Local Web запустится автоматически.",
            Self::Polish => "Dodaj pierwszy projekt — Local Web uruchomi się automatycznie.",
            Self::Ukrainian => "Додайте перший проєкт — Local Web запуститься автоматично.",
            Self::Turkish => "İlk projeyi ekleyin; Local Web otomatik olarak başlar.",
            Self::Greek => "Προσθέστε το πρώτο έργο· το Local Web ξεκινά αυτόματα.",
            Self::Hindi => "पहला प्रोजेक्ट जोड़ें; Local Web अपने आप शुरू हो जाता है।",
            Self::Chinese => "添加第一个项目，Local Web 会自动启动。",
            Self::Swedish => "Lägg till det första projektet; Local Web startar automatiskt.",
        }
    }

    // Project ledger.

    pub fn transition_starting(self) -> &'static str {
        match self {
            Self::English => "Starting",
            Self::Italiano => "Avvio",
            Self::Shqip => "Duke u nisur",
            Self::Spanish => "Iniciando",
            Self::French => "Démarrage",
            Self::Portuguese => "A iniciar",
            Self::Russian | Self::Ukrainian => "Запуск",
            Self::Polish => "Uruchamianie",
            Self::Turkish => "Başlatılıyor",
            Self::Greek => "Εκκίνηση",
            Self::Hindi => "शुरू हो रहा है",
            Self::Chinese => "启动中",
            Self::Swedish => "Startar",
        }
    }

    pub fn transition_stopping(self) -> &'static str {
        match self {
            Self::English => "Stopping",
            Self::Italiano => "Arresto",
            Self::Shqip => "Duke u ndaluar",
            Self::Spanish => "Deteniendo",
            Self::French => "Arrêt",
            Self::Portuguese => "A parar",
            Self::Russian => "Остановка",
            Self::Polish => "Zatrzymywanie",
            Self::Ukrainian => "Зупинення",
            Self::Turkish => "Durduruluyor",
            Self::Greek => "Διακοπή",
            Self::Hindi => "बंद हो रहा है",
            Self::Chinese => "停止中",
            Self::Swedish => "Stoppar",
        }
    }

    pub fn transition_restarting(self) -> &'static str {
        match self {
            Self::English => "Restarting",
            Self::Italiano => "Riavvio",
            Self::Shqip => "Duke u rinisur",
            Self::Spanish => "Reiniciando",
            Self::French => "Redémarrage",
            Self::Portuguese => "A reiniciar",
            Self::Russian | Self::Ukrainian => "Перезапуск",
            Self::Polish => "Restartowanie",
            Self::Turkish => "Yeniden başlatılıyor",
            Self::Greek => "Επανεκκίνηση",
            Self::Hindi => "पुनः शुरू हो रहा है",
            Self::Chinese => "重启中",
            Self::Swedish => "Startar om",
        }
    }

    pub fn badge_active(self) -> &'static str {
        match self {
            Self::English => copy::ACTIVE,
            Self::Italiano => "Attivo",
            Self::Shqip | Self::Swedish => "Aktiv",
            Self::Spanish => "Activo",
            Self::French => "Actif",
            Self::Portuguese => "Ativo",
            Self::Russian => "Активен",
            Self::Polish => "Aktywny",
            Self::Ukrainian => "Активний",
            Self::Turkish => "Etkin",
            Self::Greek => "Ενεργό",
            Self::Hindi => "सक्रिय",
            Self::Chinese => "活跃",
        }
    }

    pub fn badge_stopped(self) -> &'static str {
        match self {
            Self::English => copy::STOPPED,
            Self::Italiano => "Fermo",
            Self::Shqip => "I ndaluar",
            Self::Spanish => "Detenido",
            Self::French => "Arrêté",
            Self::Portuguese => "Parado",
            Self::Russian => "Остановлен",
            Self::Polish => "Zatrzymany",
            Self::Ukrainian => "Зупинено",
            Self::Turkish => "Durduruldu",
            Self::Greek => "Σταματημένο",
            Self::Hindi => "बंद",
            Self::Chinese => "已停止",
            Self::Swedish => "Stoppad",
        }
    }

    pub fn badge_recovery(self) -> &'static str {
        match self {
            Self::English => "Needs cleanup",
            Self::Italiano => "Da pulire",
            Self::Shqip => "Kërkon pastrim",
            Self::Spanish => "Requiere limpieza",
            Self::French => "Nettoyage requis",
            Self::Portuguese => "Precisa de limpeza",
            Self::Russian => "Нужна очистка",
            Self::Polish => "Wymaga czyszczenia",
            Self::Ukrainian => "Потрібне очищення",
            Self::Turkish => "Temizlik gerekli",
            Self::Greek => "Χρειάζεται καθαρισμός",
            Self::Hindi => "सफ़ाई आवश्यक",
            Self::Chinese => "需要清理",
            Self::Swedish => "Behöver rensas",
        }
    }

    pub fn recovery_hint(self) -> &'static str {
        match self {
            Self::English => {
                "The previous stop left services behind. Stop the project to clean them up, then start it again."
            }
            Self::Italiano => {
                "L'arresto precedente ha lasciato servizi attivi. Ferma il progetto per pulirli, poi avvialo di nuovo."
            }
            Self::Shqip => {
                "Ndalimi i mëparshëm la shërbime aktive. Ndalo projektin për t'i pastruar, pastaj nise përsëri."
            }
            Self::Spanish => {
                "La detención anterior dejó servicios activos. Detén el proyecto para limpiarlos y vuelve a iniciarlo."
            }
            Self::French => {
                "L'arrêt précédent a laissé des services actifs. Arrêtez le projet pour les nettoyer, puis redémarrez-le."
            }
            Self::Portuguese => {
                "A paragem anterior deixou serviços ativos. Pare o projeto para os limpar e volte a iniciá-lo."
            }
            Self::Russian => {
                "Предыдущая остановка оставила службы запущенными. Остановите проект, чтобы очистить их, затем запустите снова."
            }
            Self::Polish => {
                "Poprzednie zatrzymanie pozostawiło uruchomione usługi. Zatrzymaj projekt, aby je wyczyścić, a następnie uruchom go ponownie."
            }
            Self::Ukrainian => {
                "Попереднє зупинення залишило служби запущеними. Зупиніть проєкт, щоб очистити їх, потім запустіть знову."
            }
            Self::Turkish => {
                "Önceki durdurma servisleri açık bıraktı. Temizlemek için projeyi durdurun, sonra yeniden başlatın."
            }
            Self::Greek => {
                "Η προηγούμενη διακοπή άφησε υπηρεσίες ενεργές. Σταματήστε το έργο για καθαρισμό και μετά ξεκινήστε το ξανά."
            }
            Self::Hindi => {
                "पिछले रोकने से सेवाएँ चालू रह गईं। उन्हें साफ़ करने के लिए प्रोजेक्ट रोकें, फिर दोबारा शुरू करें।"
            }
            Self::Chinese => "上次停止后仍有服务在运行。请先停止项目进行清理，然后重新启动。",
            Self::Swedish => {
                "Föregående stopp lämnade tjänster aktiva. Stoppa projektet för att rensa dem och starta det sedan igen."
            }
        }
    }

    pub fn action_stop(self) -> &'static str {
        match self {
            Self::English => "Stop",
            Self::Italiano => "Ferma",
            Self::Shqip => "Ndalo",
            Self::Spanish => "Detener",
            Self::French => "Arrêter",
            Self::Portuguese => "Parar",
            Self::Russian => "Остановить",
            Self::Polish => "Zatrzymaj",
            Self::Ukrainian => "Зупинити",
            Self::Turkish => "Durdur",
            Self::Greek => "Διακοπή",
            Self::Hindi => "बंद करें",
            Self::Chinese => "停止",
            Self::Swedish => "Stoppa",
        }
    }

    pub fn action_restart(self) -> &'static str {
        match self {
            Self::English => "Restart",
            Self::Italiano => "Riavvia",
            Self::Shqip => "Rinise",
            Self::Spanish | Self::Portuguese => "Reiniciar",
            Self::French => "Redémarrer",
            Self::Russian => "Перезапустить",
            Self::Polish => "Restartuj",
            Self::Ukrainian => "Перезапустити",
            Self::Turkish => "Yeniden başlat",
            Self::Greek => "Επανεκκίνηση",
            Self::Hindi => "पुनः शुरू करें",
            Self::Chinese => "重启",
            Self::Swedish => "Starta om",
        }
    }

    pub fn action_open(self) -> &'static str {
        match self {
            Self::English => "Open",
            Self::Italiano => "Apri",
            Self::Shqip => "Hap",
            Self::Spanish | Self::Portuguese => "Abrir",
            Self::French => "Ouvrir",
            Self::Russian => "Открыть",
            Self::Polish => "Otwórz",
            Self::Ukrainian => "Відкрити",
            Self::Turkish => "Aç",
            Self::Greek => "Άνοιγμα",
            Self::Hindi => "खोलें",
            Self::Chinese => "打开",
            Self::Swedish => "Öppna",
        }
    }

    pub fn action_delete(self) -> &'static str {
        match self {
            Self::English => "Remove",
            Self::Italiano => "Elimina",
            Self::Shqip => "Fshi",
            Self::Spanish => "Eliminar",
            Self::French => "Supprimer",
            Self::Portuguese => "Excluir",
            Self::Russian => "Удалить",
            Self::Polish => "Usuń",
            Self::Ukrainian => "Видалити",
            Self::Turkish => "Sil",
            Self::Greek => "Διαγραφή",
            Self::Hindi => "हटाएँ",
            Self::Chinese => "删除",
            Self::Swedish => "Ta bort",
        }
    }

    pub fn action_edit(self) -> &'static str {
        match self {
            Self::English => "Edit",
            Self::Italiano => "Modifica",
            Self::Shqip => "Ndrysho",
            Self::Spanish | Self::Portuguese => "Editar",
            Self::French => "Modifier",
            Self::Russian => "Изменить",
            Self::Polish => "Edytuj",
            Self::Ukrainian => "Змінити",
            Self::Turkish => "Düzenle",
            Self::Greek => "Επεξεργασία",
            Self::Hindi => "संपादित करें",
            Self::Chinese => "编辑",
            Self::Swedish => "Redigera",
        }
    }

    pub fn tray_quit(self) -> &'static str {
        match self {
            Self::English => "Quit desktop app",
            Self::Italiano => "Esci",
            Self::Shqip => "Dil",
            Self::Spanish => "Salir",
            Self::French => "Quitter",
            Self::Portuguese => "Sair",
            Self::Russian => "Выйти",
            Self::Polish => "Zakończ",
            Self::Ukrainian => "Вийти",
            Self::Turkish => "Çık",
            Self::Greek => "Έξοδος",
            Self::Hindi => "बाहर निकलें",
            Self::Chinese => "退出",
            Self::Swedish => "Avsluta",
        }
    }

    pub fn action_start(self) -> &'static str {
        match self {
            Self::English => "Start",
            Self::Italiano => "Avvia",
            Self::Shqip => "Nis",
            Self::Spanish | Self::Portuguese => "Iniciar",
            Self::French => "Démarrer",
            Self::Russian => "Запустить",
            Self::Polish => "Uruchom",
            Self::Ukrainian => "Запустити",
            Self::Turkish => "Başlat",
            Self::Greek => "Εκκίνηση",
            Self::Hindi => "शुरू करें",
            Self::Chinese => "启动",
            Self::Swedish => "Starta",
        }
    }

    pub fn supervisor_tag(self) -> &'static str {
        if self == Self::English {
            copy::WORKER
        } else {
            self.supervisor_title()
        }
    }

    // Add-project view.

    pub fn add_title(self) -> &'static str {
        self.nav_add()
    }

    pub fn cancel(self) -> &'static str {
        match self {
            Self::English => "Cancel",
            Self::Italiano => "Annulla",
            Self::Shqip => "Anulo",
            Self::Spanish | Self::Portuguese => "Cancelar",
            Self::French => "Annuler",
            Self::Russian => "Отмена",
            Self::Polish => "Anuluj",
            Self::Ukrainian => "Скасувати",
            Self::Turkish => "İptal",
            Self::Greek => "Άκυρο",
            Self::Hindi => "रद्द करें",
            Self::Chinese => "取消",
            Self::Swedish => "Avbryt",
        }
    }

    pub fn dismiss(self) -> &'static str {
        match self {
            Self::English => "Dismiss",
            Self::Italiano => "Chiudi",
            Self::Shqip => "Mbyll",
            Self::Spanish => "Cerrar",
            Self::French => "Fermer",
            Self::Portuguese => "Fechar",
            Self::Russian => "Закрыть",
            Self::Polish => "Zamknij",
            Self::Ukrainian => "Закрити",
            Self::Turkish => "Kapat",
            Self::Greek => "Κλείσιμο",
            Self::Hindi => "बंद करें",
            Self::Chinese => "关闭",
            Self::Swedish => "Stäng",
        }
    }

    pub fn create_project(self) -> &'static str {
        match self {
            Self::English => "Add project",
            Self::Italiano => "Aggiungi progetto",
            Self::Shqip => "Shto projekt",
            Self::Spanish => "Añadir proyecto",
            Self::French => "Ajouter un projet",
            Self::Portuguese => "Adicionar projeto",
            Self::Russian => "Добавить проект",
            Self::Polish => "Dodaj projekt",
            Self::Ukrainian => "Додати проєкт",
            Self::Turkish => "Proje ekle",
            Self::Greek => "Προσθήκη έργου",
            Self::Hindi => "प्रोजेक्ट जोड़ें",
            Self::Chinese => "添加项目",
            Self::Swedish => "Lägg till projekt",
        }
    }

    pub fn edit_title(self) -> &'static str {
        match self {
            Self::English => "Edit project",
            Self::Italiano => "Modifica progetto",
            Self::Shqip => "Ndrysho projektin",
            Self::Spanish => "Editar proyecto",
            Self::French => "Modifier le projet",
            Self::Portuguese => "Editar projeto",
            Self::Russian => "Изменить проект",
            Self::Polish => "Edytuj projekt",
            Self::Ukrainian => "Змінити проєкт",
            Self::Turkish => "Projeyi düzenle",
            Self::Greek => "Επεξεργασία έργου",
            Self::Hindi => "प्रोजेक्ट संपादित करें",
            Self::Chinese => "编辑项目",
            Self::Swedish => "Redigera projekt",
        }
    }

    pub fn save_changes(self) -> &'static str {
        match self {
            Self::English => "Save changes",
            Self::Italiano => "Salva modifiche",
            Self::Shqip => "Ruaj ndryshimet",
            Self::Spanish => "Guardar cambios",
            Self::French => "Enregistrer",
            Self::Portuguese => "Guardar alterações",
            Self::Russian => "Сохранить изменения",
            Self::Polish => "Zapisz zmiany",
            Self::Ukrainian => "Зберегти зміни",
            Self::Turkish => "Değişiklikleri kaydet",
            Self::Greek => "Αποθήκευση αλλαγών",
            Self::Hindi => "परिवर्तन सहेजें",
            Self::Chinese => "保存更改",
            Self::Swedish => "Spara ändringar",
        }
    }

    pub fn edit_identity_note(self) -> &'static str {
        match self {
            Self::English => "Edit runtime and services. Name, domain and folder stay fixed.",
            Self::Italiano => {
                "Percorso, nome e dominio restano fissi. Qui puoi cambiare runtime e servizi."
            }
            Self::Shqip => {
                "Rruga, emri dhe domain-i mbeten fiks. Ndrysho runtime-in dhe shërbimet këtu."
            }
            Self::Spanish => {
                "La ruta, el nombre y el dominio no cambian. Aquí puedes cambiar el runtime y los servicios."
            }
            Self::French => {
                "Le chemin, le nom et le domaine restent fixes. Modifiez ici le runtime et les services."
            }
            Self::Portuguese => {
                "O caminho, o nome e o domínio permanecem fixos. Altere aqui o runtime e os serviços."
            }
            Self::Russian => {
                "Путь, имя и домен остаются неизменными. Здесь можно изменить runtime и сервисы."
            }
            Self::Polish => {
                "Ścieżka, nazwa i domena pozostają stałe. Tutaj zmienisz runtime i usługi."
            }
            Self::Ukrainian => {
                "Шлях, назва й домен залишаються незмінними. Тут можна змінити runtime і сервіси."
            }
            Self::Turkish => {
                "Yol, ad ve alan adı sabit kalır. Runtime ve hizmetleri burada değiştirin."
            }
            Self::Greek => {
                "Η διαδρομή, το όνομα και ο τομέας μένουν σταθερά. Αλλάξτε εδώ το runtime και τις υπηρεσίες."
            }
            Self::Hindi => "पथ, नाम और डोमेन स्थिर रहते हैं। यहाँ runtime और सेवाएँ बदलें।",
            Self::Chinese => "路径、名称和域名保持不变。在此更改运行时和服务。",
            Self::Swedish => "Sökväg, namn och domän är låsta. Ändra runtime och tjänster här.",
        }
    }

    pub fn edit_restart_note(self) -> &'static str {
        match self {
            Self::English => "Running projects restart when you save.",
            Self::Italiano => "Il salvataggio riavvia il progetto se è in esecuzione.",
            Self::Shqip => "Ruajtja e rinis projektin nëse është duke u ekzekutuar.",
            Self::Spanish => "Guardar reinicia el proyecto si está en ejecución.",
            Self::French => "L'enregistrement redémarre le projet s'il est en cours d'exécution.",
            Self::Portuguese => "Guardar reinicia o projeto se estiver em execução.",
            Self::Russian => "Сохранение перезапустит проект, если он запущен.",
            Self::Polish => "Zapisanie ponownie uruchomi projekt, jeśli działa.",
            Self::Ukrainian => "Збереження перезапустить проєкт, якщо він запущений.",
            Self::Turkish => "Kaydetmek, proje çalışıyorsa yeniden başlatır.",
            Self::Greek => "Η αποθήκευση επανεκκινεί το έργο αν εκτελείται.",
            Self::Hindi => "सहेजने पर प्रोजेक्ट चल रहा हो तो पुनः आरंभ होगा।",
            Self::Chinese => "保存后，运行中的项目将重新启动。",
            Self::Swedish => "Sparandet startar om projektet om det körs.",
        }
    }

    pub fn operation_busy(self) -> &'static str {
        match self {
            Self::English => "Working…",
            Self::Italiano => "Operazione in corso…",
            Self::Shqip => "Duke punuar…",
            Self::Spanish => "Procesando…",
            Self::French => "En cours…",
            Self::Portuguese => "Em curso…",
            Self::Russian => "Выполняется…",
            Self::Polish => "Przetwarzanie…",
            Self::Ukrainian => "Виконується…",
            Self::Turkish => "İşleniyor…",
            Self::Greek => "Σε εξέλιξη…",
            Self::Hindi => "काम चल रहा है…",
            Self::Chinese => "处理中…",
            Self::Swedish => "Arbetar…",
        }
    }

    pub fn source_title(self) -> &'static str {
        match self {
            Self::English => "Source code",
            Self::Italiano => "Codice sorgente",
            Self::Shqip => "Kodi burimor",
            Self::Spanish => "Código fuente",
            Self::French => "Code source",
            Self::Portuguese => "Código-fonte",
            Self::Russian => "Исходный код",
            Self::Polish => "Kod źródłowy",
            Self::Ukrainian => "Вихідний код",
            Self::Turkish => "Kaynak kodu",
            Self::Greek => "Πηγαίος κώδικας",
            Self::Hindi => "स्रोत कोड",
            Self::Chinese => "源代码",
            Self::Swedish => "Källkod",
        }
    }

    pub fn source_body(self) -> &'static str {
        match self {
            Self::English => "Your source files stay in this folder.",
            Self::Italiano => {
                "La cartella resta di tua proprietà e non verrà mai eliminata da Local Web."
            }
            Self::Shqip => "Dosja mbetet e jotja; Local Web nuk e fshin kurrë.",
            Self::Spanish => "La carpeta sigue siendo tuya; Local Web nunca la elimina.",
            Self::French => "Le dossier reste le vôtre ; Local Web ne le supprime jamais.",
            Self::Portuguese => "A pasta continua a ser sua; o Local Web nunca a elimina.",
            Self::Russian => "Папка остаётся вашей; Local Web никогда её не удаляет.",
            Self::Polish => "Folder pozostaje twój; Local Web nigdy go nie usuwa.",
            Self::Ukrainian => "Тека залишається вашою; Local Web ніколи її не видаляє.",
            Self::Turkish => "Klasör sizin kalır; Local Web onu asla silmez.",
            Self::Greek => "Ο φάκελος παραμένει δικός σας· το Local Web δεν τον διαγράφει ποτέ.",
            Self::Hindi => "फ़ोल्डर आपका ही रहता है; Local Web उसे कभी नहीं हटाता।",
            Self::Chinese => "文件夹始终归你所有；Local Web 绝不会删除它。",
            Self::Swedish => "Mappen förblir din; Local Web raderar den aldrig.",
        }
    }

    pub fn path_label(self) -> &'static str {
        match self {
            Self::English => "Source folder",
            Self::Italiano => "Cartella sorgente",
            Self::Shqip => "Dosja burimore",
            Self::Spanish => "Carpeta de origen",
            Self::French => "Dossier source",
            Self::Portuguese => "Pasta de origem",
            Self::Russian => "Папка с исходниками",
            Self::Polish => "Folder źródłowy",
            Self::Ukrainian => "Тека з вихідним кодом",
            Self::Turkish => "Kaynak klasörü",
            Self::Greek => "Φάκελος πηγαίου κώδικα",
            Self::Hindi => "स्रोत फ़ोल्डर",
            Self::Chinese => "源文件夹",
            Self::Swedish => "Källkodsmapp",
        }
    }

    pub fn browse(self) -> &'static str {
        match self {
            Self::English => "Browse",
            Self::Italiano => "Sfoglia",
            Self::Shqip => "Shfleto",
            Self::Spanish => "Examinar",
            Self::French => "Parcourir",
            Self::Portuguese => "Procurar",
            Self::Russian => "Обзор",
            Self::Polish => "Przeglądaj",
            Self::Ukrainian => "Огляд",
            Self::Turkish => "Gözat",
            Self::Greek => "Περιήγηση",
            Self::Hindi => "ब्राउज़ करें",
            Self::Chinese => "浏览",
            Self::Swedish => "Bläddra",
        }
    }

    pub fn name_label(self) -> &'static str {
        match self {
            Self::English => "Name",
            Self::Italiano | Self::Portuguese => "Nome",
            Self::Shqip => "Emri",
            Self::Spanish => "Nombre",
            Self::French => "Nom",
            Self::Russian => "Имя",
            Self::Polish => "Nazwa",
            Self::Ukrainian => "Назва",
            Self::Turkish => "Ad",
            Self::Greek => "Όνομα",
            Self::Hindi => "नाम",
            Self::Chinese => "名称",
            Self::Swedish => "Namn",
        }
    }

    pub fn host_label(self) -> &'static str {
        match self {
            Self::English => "Local domain",
            Self::Italiano => "Dominio locale",
            Self::Shqip => "Domain-i lokal",
            Self::Spanish => "Dominio local",
            Self::French => "Domaine local",
            Self::Portuguese => "Domínio local",
            Self::Russian => "Локальный домен",
            Self::Polish => "Domena lokalna",
            Self::Ukrainian => "Локальний домен",
            Self::Turkish => "Yerel alan adı",
            Self::Greek => "Τοπικός τομέας",
            Self::Hindi => "स्थानीय डोमेन",
            Self::Chinese => "本地域名",
            Self::Swedish => "Lokal domän",
        }
    }

    pub fn docroot_label(self) -> &'static str {
        match self {
            Self::English | Self::Italiano => "Document root",
            Self::Shqip => "Rrënja e dokumenteve",
            Self::Spanish => "Raíz del documento",
            Self::French => "Racine du document",
            Self::Portuguese => "Raiz do documento",
            Self::Russian => "Корень документов",
            Self::Polish => "Katalog główny",
            Self::Ukrainian => "Корінь документів",
            Self::Turkish => "Belge kökü",
            Self::Greek => "Ρίζα εγγράφων",
            Self::Hindi => "दस्तावेज़ रूट",
            Self::Chinese => "文档根目录",
            Self::Swedish => "Dokumentrot",
        }
    }

    pub fn profile_label(self) -> &'static str {
        match self {
            Self::English => "App preset",
            Self::Italiano => "Preset applicazione",
            Self::Shqip => "Paracaktimi i aplikacionit",
            Self::Spanish => "Preajuste de aplicación",
            Self::French => "Préréglage d'application",
            Self::Portuguese => "Predefinição de aplicação",
            Self::Russian => "Профиль приложения",
            Self::Polish => "Profil aplikacji",
            Self::Ukrainian => "Профіль застосунку",
            Self::Turkish => "Uygulama hazır ayarı",
            Self::Greek => "Προεπιλογή εφαρμογής",
            Self::Hindi => "एप्लिकेशन प्रीसेट",
            Self::Chinese => "应用预设",
            Self::Swedish => "Applikationsförval",
        }
    }

    pub fn services_title(self) -> &'static str {
        match self {
            Self::English => "Runtime and services",
            Self::Italiano => "Runtime e servizi",
            Self::Shqip => "Runtime dhe shërbimet",
            Self::Spanish => "Runtime y servicios",
            Self::French => "Runtime et services",
            Self::Portuguese => "Runtime e serviços",
            Self::Russian => "Runtime и сервисы",
            Self::Polish => "Runtime i usługi",
            Self::Ukrainian => "Runtime та сервіси",
            Self::Turkish => "Runtime ve servisler",
            Self::Greek => "Runtime και υπηρεσίες",
            Self::Hindi => "Runtime और सेवाएँ",
            Self::Chinese => "Runtime 和服务",
            Self::Swedish => "Runtime och tjänster",
        }
    }

    pub fn services_body(self) -> &'static str {
        match self {
            Self::English => "Choose PHP and the services your app needs.",
            Self::Italiano => {
                "Scegli runtime e servizi opzionali. Web server, PHP e database sono condivisi; Redis, Mailpit e worker sono per progetto."
            }
            Self::Shqip => {
                "Zgjidh runtime dhe shërbimet opsionale. Web serverët, PHP dhe bazat e të dhënave ndahen; Redis, Mailpit dhe worker-at janë për projekt."
            }
            Self::Spanish => {
                "Elige el runtime y los servicios opcionales. Servidores web, PHP y bases de datos son compartidos; Redis, Mailpit y los workers son por proyecto."
            }
            Self::French => {
                "Choisissez le runtime et les services optionnels. Les serveurs web, PHP et les bases de données sont partagés ; Redis, Mailpit et les workers sont propres à chaque projet."
            }
            Self::Portuguese => {
                "Escolha o runtime e os serviços opcionais. Servidores web, PHP e bases de dados são partilhados; Redis, Mailpit e workers são por projeto."
            }
            Self::Russian => {
                "Выберите runtime и дополнительные сервисы. Веб-серверы, PHP и базы данных общие; Redis, Mailpit и worker — для каждого проекта."
            }
            Self::Polish => {
                "Wybierz runtime i usługi opcjonalne. Serwery WWW, PHP i bazy danych są współdzielone; Redis, Mailpit i workers są per projekt."
            }
            Self::Ukrainian => {
                "Виберіть runtime та додаткові сервіси. Вебсервери, PHP і бази даних спільні; Redis, Mailpit і workers — для кожного проєкту."
            }
            Self::Turkish => {
                "Runtime ve isteğe bağlı servisleri seçin. Web sunucuları, PHP ve veritabanları paylaşılır; Redis, Mailpit ve worker'lar proje başındır."
            }
            Self::Greek => {
                "Επιλέξτε το runtime και τις προαιρετικές υπηρεσίες. Οι διακομιστές ιστού, η PHP και οι βάσεις δεδομένων είναι κοινόχρηστα· τα Redis, Mailpit και workers είναι ανά έργο."
            }
            Self::Hindi => {
                "Runtime और वैकल्पिक सेवाएँ चुनें। वेब सर्वर, PHP और डेटाबेस साझा हैं; Redis, Mailpit और worker प्रति प्रोजेक्ट हैं।"
            }
            Self::Chinese => {
                "选择 runtime 和可选服务。Web 服务器、PHP 和数据库为共享；Redis、Mailpit 和 worker 按项目配置。"
            }
            Self::Swedish => {
                "Välj runtime och valfria tjänster. Webbservrar, PHP och databaser delas; Redis, Mailpit och workers är per projekt."
            }
        }
    }

    pub fn autostart_label(self) -> &'static str {
        match self {
            Self::English | Self::Polish | Self::Swedish => "Autostart",
            Self::Italiano => "Avvio automatico",
            Self::Shqip => "Nisja automatike",
            Self::Spanish => "Inicio automático",
            Self::French => "Démarrage automatique",
            Self::Portuguese => "Início automático",
            Self::Russian | Self::Ukrainian => "Автозапуск",
            Self::Turkish => "Otomatik başlatma",
            Self::Greek => "Αυτόματη εκκίνηση",
            Self::Hindi => "स्वतः शुरू",
            Self::Chinese => "自动启动",
        }
    }

    pub fn autostart_check(self) -> &'static str {
        match self {
            Self::English => "Start when Local Web starts",
            Self::Italiano => "Avvia al prossimo avvio di Local Web",
            Self::Shqip => "Nise në nisjen tjetër të Local Web",
            Self::Spanish => "Iniciar en el próximo arranque de Local Web",
            Self::French => "Démarrer au prochain lancement de Local Web",
            Self::Portuguese => "Iniciar no próximo arranque do Local Web",
            Self::Russian => "Запускать при следующем старте Local Web",
            Self::Polish => "Uruchom przy następnym starcie Local Web",
            Self::Ukrainian => "Запускати при наступному старті Local Web",
            Self::Turkish => "Sonraki Local Web başlatmasında başlat",
            Self::Greek => "Εκκίνηση στην επόμενη εκκίνηση του Local Web",
            Self::Hindi => "अगली Local Web शुरुआत पर चालू करें",
            Self::Chinese => "下次启动 Local Web 时自动运行",
            Self::Swedish => "Starta vid nästa Local Web-start",
        }
    }

    pub fn db_none(self) -> &'static str {
        match self {
            Self::English => "None",
            Self::Italiano => "Nessuno",
            Self::Shqip => "Asnjë",
            Self::Spanish => "Ninguna",
            Self::French => "Aucune",
            Self::Portuguese => "Nenhuma",
            Self::Russian => "Нет",
            Self::Polish => "Brak",
            Self::Ukrainian => "Немає",
            Self::Turkish => "Yok",
            Self::Greek => "Καμία",
            Self::Hindi => "कोई नहीं",
            Self::Chinese => "无",
            Self::Swedish => "Ingen",
        }
    }

    pub fn cache_none(self) -> &'static str {
        match self {
            Self::English => "None",
            Self::Italiano => "Nessuna",
            Self::Shqip => "Asnjë",
            Self::Spanish => "Ninguna",
            Self::French => "Aucun",
            Self::Portuguese => "Nenhuma",
            Self::Russian => "Нет",
            Self::Polish => "Brak",
            Self::Ukrainian => "Немає",
            Self::Turkish => "Yok",
            Self::Greek => "Καμία",
            Self::Hindi => "कोई नहीं",
            Self::Chinese => "无",
            Self::Swedish => "Ingen",
        }
    }

    pub fn supervisor_title(self) -> &'static str {
        match self {
            Self::English => copy::BACKGROUND_WORKER,
            Self::Italiano
            | Self::Shqip
            | Self::Spanish
            | Self::French
            | Self::Portuguese
            | Self::Russian
            | Self::Polish
            | Self::Ukrainian
            | Self::Turkish
            | Self::Greek
            | Self::Hindi
            | Self::Chinese
            | Self::Swedish => "Supervisor",
        }
    }

    pub fn supervisor_check(self) -> &'static str {
        match self {
            Self::English => "Run a background worker",
            Self::Italiano => "Attiva Supervisor per questo progetto",
            Self::Shqip => "Aktivizo Supervisor për këtë projekt",
            Self::Spanish => "Activar Supervisor para este proyecto",
            Self::French => "Activer Supervisor pour ce projet",
            Self::Portuguese => "Ativar o Supervisor para este projeto",
            Self::Russian => "Включить Supervisor для этого проекта",
            Self::Polish => "Włącz Supervisor dla tego projektu",
            Self::Ukrainian => "Увімкнути Supervisor для цього проєкту",
            Self::Turkish => "Bu proje için Supervisor'ı etkinleştir",
            Self::Greek => "Ενεργοποίηση Supervisor για αυτό το έργο",
            Self::Hindi => "इस प्रोजेक्ट के लिए Supervisor सक्षम करें",
            Self::Chinese => "为此项目启用 Supervisor",
            Self::Swedish => "Aktivera Supervisor för detta projekt",
        }
    }

    pub fn supervisor_preset_label(self) -> &'static str {
        match self {
            Self::English | Self::Italiano => "Preset",
            Self::Shqip => "Paracaktimi",
            Self::Spanish => "Preajuste",
            Self::French => "Préréglage",
            Self::Portuguese => "Predefinição",
            Self::Russian => "Профиль",
            Self::Polish => "Profil",
            Self::Ukrainian => "Профіль",
            Self::Turkish => "Hazır ayar",
            Self::Greek => "Προεπιλογή",
            Self::Hindi => "प्रीसेट",
            Self::Chinese => "预设",
            Self::Swedish => "Förval",
        }
    }

    pub fn supervisor_custom(self) -> &'static str {
        match self {
            Self::English => "Use a custom command",
            Self::Italiano => "Usa un comando personalizzato",
            Self::Shqip => "Përdor komandë të personalizuar",
            Self::Spanish => "Usar un comando personalizado",
            Self::French => "Utiliser une commande personnalisée",
            Self::Portuguese => "Usar um comando personalizado",
            Self::Russian => "Использовать свою команду",
            Self::Polish => "Użyj własnej komendy",
            Self::Ukrainian => "Використати власну команду",
            Self::Turkish => "Özel komut kullan",
            Self::Greek => "Χρήση προσαρμοσμένης εντολής",
            Self::Hindi => "कस्टम कमांड उपयोग करें",
            Self::Chinese => "使用自定义命令",
            Self::Swedish => "Använd ett anpassat kommando",
        }
    }

    pub fn supervisor_executable(self) -> &'static str {
        match self {
            Self::English => "Worker executable",
            Self::Italiano => "Eseguibile worker",
            Self::Shqip => "Ekzekutuesi i worker-it",
            Self::Spanish => "Ejecutable del worker",
            Self::French => "Exécutable du worker",
            Self::Portuguese => "Executável do worker",
            Self::Russian => "Исполняемый файл воркера",
            Self::Polish => "Plik wykonywalny workera",
            Self::Ukrainian => "Виконуваний файл воркера",
            Self::Turkish => "Worker yürütülebilir dosyası",
            Self::Greek => "Εκτελέσιμο του worker",
            Self::Hindi => "वर्कर निष्पादन योग्य फ़ाइल",
            Self::Chinese => "worker 可执行文件",
            Self::Swedish => "Workerns körbara fil",
        }
    }

    pub fn supervisor_executable_hint(self) -> &'static str {
        match self {
            Self::English => "@php or executable path",
            Self::Italiano => "@php oppure percorso eseguibile",
            Self::Shqip => "@php ose shtegu i ekzekutuesit",
            Self::Spanish => "@php o ruta del ejecutable",
            Self::French => "@php ou chemin de l'exécutable",
            Self::Portuguese => "@php ou caminho do executável",
            Self::Russian => "@php или путь к исполняемому файлу",
            Self::Polish => "@php lub ścieżka do pliku wykonywalnego",
            Self::Ukrainian => "@php або шлях до виконуваного файлу",
            Self::Turkish => "@php veya yürütülebilir dosya yolu",
            Self::Greek => "@php ή διαδρομή εκτελέσιμου",
            Self::Hindi => "@php या निष्पादन योग्य फ़ाइल का पथ",
            Self::Chinese => "@php 或可执行文件路径",
            Self::Swedish => "@php eller sökväg till körbar fil",
        }
    }

    pub fn supervisor_args(self) -> &'static str {
        match self {
            Self::English => "Worker arguments",
            Self::Italiano => "Argomenti worker",
            Self::Shqip => "Argumentet e worker-it",
            Self::Spanish => "Argumentos del worker",
            Self::French => "Arguments du worker",
            Self::Portuguese => "Argumentos do worker",
            Self::Russian => "Аргументы воркера",
            Self::Polish => "Argumenty workera",
            Self::Ukrainian => "Аргументи воркера",
            Self::Turkish => "Worker argümanları",
            Self::Greek => "Ορίσματα του worker",
            Self::Hindi => "वर्कर आर्ग्युमेंट",
            Self::Chinese => "worker 参数",
            Self::Swedish => "Workerns argument",
        }
    }

    pub fn supervisor_args_hint(self) -> &'static str {
        match self {
            Self::English => "One argument per line",
            Self::Italiano => "Un argomento per riga",
            Self::Shqip => "Një argument për rresht",
            Self::Spanish => "Un argumento por línea",
            Self::French => "Un argument par ligne",
            Self::Portuguese => "Um argumento por linha",
            Self::Russian => "Один аргумент на строку",
            Self::Polish => "Jeden argument na wiersz",
            Self::Ukrainian => "Один аргумент на рядок",
            Self::Turkish => "Her satıra bir argüman",
            Self::Greek => "Ένα όρισμα ανά γραμμή",
            Self::Hindi => "प्रति पंक्ति एक आर्ग्युमेंट",
            Self::Chinese => "每行一个参数",
            Self::Swedish => "Ett argument per rad",
        }
    }

    pub fn supervisor_args_note(self) -> &'static str {
        match self {
            Self::English => "One literal argument per line; no shell expansion.",
            Self::Italiano => "Ogni riga è un argomento separato. Non viene usata una shell.",
            Self::Shqip => "Secila rresht është argument më vete. Nuk përdoret shell.",
            Self::Spanish => "Cada línea es un argumento separado. No se usa shell.",
            Self::French => "Chaque ligne est un argument distinct. Aucun shell n'est utilisé.",
            Self::Portuguese => "Cada linha é um argumento separado. Não é usada nenhuma shell.",
            Self::Russian => "Каждая строка — отдельный аргумент. Shell не используется.",
            Self::Polish => "Każdy wiersz to osobny argument. Shell nie jest używany.",
            Self::Ukrainian => "Кожен рядок — окремий аргумент. Shell не використовується.",
            Self::Turkish => "Her satır ayrı bir argümandır. Shell kullanılmaz.",
            Self::Greek => "Κάθε γραμμή είναι ξεχωριστό όρισμα. Δεν χρησιμοποιείται shell.",
            Self::Hindi => "हर पंक्ति अलग आर्ग्युमेंट है। कोई shell उपयोग नहीं होता।",
            Self::Chinese => "每行是独立参数。不使用 shell。",
            Self::Swedish => "Varje rad är ett separat argument. Ingen shell används.",
        }
    }

    pub fn cron_title(self) -> &'static str {
        match self {
            Self::English => "Scheduled tasks",
            Self::Italiano => "Attività pianificate",
            Self::Shqip => "Detyra të planifikuara",
            Self::Spanish => "Tareas programadas",
            Self::French => "Tâches planifiées",
            Self::Portuguese => "Tarefas agendadas",
            Self::Russian => "Запланированные задачи",
            Self::Polish => "Zadania zaplanowane",
            Self::Ukrainian => "Заплановані завдання",
            Self::Turkish => "Zamanlanmış görevler",
            Self::Greek => "Προγραμματισμένες εργασίες",
            Self::Hindi => "निर्धारित कार्य",
            Self::Chinese => "计划任务",
            Self::Swedish => "Schemalagda uppgifter",
        }
    }

    pub fn cron_check(self) -> &'static str {
        match self {
            Self::English => "Run with the project",
            Self::Italiano => "Esegui attività pianificate con il progetto",
            Self::Shqip => "Ekzekuto detyrat e planifikuara me projektin",
            Self::Spanish => "Ejecutar tareas programadas con el proyecto",
            Self::French => "Exécuter les tâches planifiées avec le projet",
            Self::Portuguese => "Executar tarefas agendadas com o projeto",
            Self::Russian => "Запускать запланированные задачи вместе с проектом",
            Self::Polish => "Uruchamiaj zadania zaplanowane z projektem",
            Self::Ukrainian => "Запускати заплановані завдання разом із проєктом",
            Self::Turkish => "Zamanlanmış görevleri projeyle çalıştır",
            Self::Greek => "Εκτέλεση προγραμματισμένων εργασιών με το έργο",
            Self::Hindi => "प्रोजेक्ट के साथ निर्धारित कार्य चलाएँ",
            Self::Chinese => "随项目运行计划任务",
            Self::Swedish => "Kör schemalagda uppgifter med projektet",
        }
    }

    pub fn cron_lines(self) -> &'static str {
        match self {
            Self::English => "Schedules",
            Self::Italiano => "Pianificazioni",
            Self::Shqip => "Planifikimet",
            Self::Spanish => "Programaciones",
            Self::French => "Planifications",
            Self::Portuguese => "Agendamentos",
            Self::Russian => "Расписания",
            Self::Polish => "Harmonogramy",
            Self::Ukrainian => "Розклади",
            Self::Turkish => "Zamanlamalar",
            Self::Greek => "Χρονοδιαγράμματα",
            Self::Hindi => "शेड्यूल",
            Self::Chinese => "调度",
            Self::Swedish => "Scheman",
        }
    }

    pub fn cron_note(self) -> &'static str {
        match self {
            Self::English => {
                "One per line: minute hour day month weekday command. @php uses project PHP. Blank uses the preset, if available."
            }
            Self::Italiano => {
                "Una per riga: minuti ore giorno mese settimana + comando. @php indica il PHP del progetto. Se vuota, vale la pianificazione del profilo dove prevista."
            }
            Self::Shqip => {
                "Një për rresht: minuta orë ditë muaj ditë-jave + komanda. @php është PHP e projektit. Bosh përdor paracaktimin e profilit ku ekziston."
            }
            Self::Spanish => {
                "Una por línea: minutos horas día mes día-semana + comando. @php es el PHP del proyecto. Vacío usa el valor del perfil cuando existe."
            }
            Self::French => {
                "Une par ligne : minutes heures jour mois jour-semaine + commande. @php correspond au PHP du projet. Vide utilise la valeur du profil lorsqu'elle existe."
            }
            Self::Portuguese => {
                "Uma por linha: minutos horas dia mês dia-da-semana + comando. @php é o PHP do projeto. Vazio usa o valor do perfil quando existe."
            }
            Self::Russian => {
                "По одному в строке: минуты часы день месяц день-недели + команда. @php — PHP проекта. Пусто — значение профиля, где оно есть."
            }
            Self::Polish => {
                "Jedna na wiersz: minuty godziny dzień miesiąc dzień-tygodnia + komenda. @php to PHP projektu. Puste używa wartości profilu, jeśli istnieje."
            }
            Self::Ukrainian => {
                "Один на рядок: хвилини години день місяць день-тижня + команда. @php — PHP проєкту. Порожньо — значення профілю, де воно є."
            }
            Self::Turkish => {
                "Her satıra bir tane: dakika saat gün ay haftanın-günü + komut. @php projenin PHP'sidir. Boş bırakılırsa profil varsayılanı kullanılır."
            }
            Self::Greek => {
                "Ένα ανά γραμμή: λεπτά ώρες ημέρα μήνας ημέρα-εβδομάδας + εντολή. Το @php είναι η PHP του έργου. Κενό χρησιμοποιεί την προεπιλογή του προφίλ όπου υπάρχει."
            }
            Self::Hindi => {
                "प्रति पंक्ति एक: मिनट घंटे दिन महीना सप्ताह-का-दिन + कमांड। @php प्रोजेक्ट की PHP है। खाली छोड़ने पर प्रोफ़ाइल डिफ़ॉल्ट उपयोग होता है जहाँ मौजूद हो।"
            }
            Self::Chinese => {
                "每行一条：分 时 日 月 星期 + 命令。@php 表示项目的 PHP。留空则使用预设默认值（如有）。"
            }
            Self::Swedish => {
                "En per rad: minuter timmar dag månad veckodag + kommando. @php är projektets PHP. Tomt använder profilens standard där en sådan finns."
            }
        }
    }

    pub fn mail_title(self) -> &'static str {
        match self {
            Self::English => "Test email",
            Self::Italiano => "Email di sviluppo",
            Self::Shqip => "Email zhvillimi",
            Self::Spanish => "Email de desarrollo",
            Self::French => "Email de développement",
            Self::Portuguese => "Email de desenvolvimento",
            Self::Russian => "Почта для разработки",
            Self::Polish => "Poczta deweloperska",
            Self::Ukrainian => "Пошта для розробки",
            Self::Turkish => "Geliştirme e-postası",
            Self::Greek => "Email ανάπτυξης",
            Self::Hindi => "डेव ईमेल",
            Self::Chinese => "开发邮件",
            Self::Swedish => "Utvecklingsmejl",
        }
    }

    pub fn mail_check(self) -> &'static str {
        match self {
            Self::English => "Capture email with Mailpit",
            Self::Italiano => "Attiva Mailpit per questo progetto",
            Self::Shqip => "Aktivizo Mailpit për këtë projekt",
            Self::Spanish => "Activar Mailpit para este proyecto",
            Self::French => "Activer Mailpit pour ce projet",
            Self::Portuguese => "Ativar o Mailpit para este projeto",
            Self::Russian => "Включить Mailpit для этого проекта",
            Self::Polish => "Włącz Mailpit dla tego projektu",
            Self::Ukrainian => "Увімкнути Mailpit для цього проєкту",
            Self::Turkish => "Bu proje için Mailpit'i etkinleştir",
            Self::Greek => "Ενεργοποίηση Mailpit για αυτό το έργο",
            Self::Hindi => "इस प्रोजेक्ट के लिए Mailpit सक्षम करें",
            Self::Chinese => "为此项目启用 Mailpit",
            Self::Swedish => "Aktivera Mailpit för detta projekt",
        }
    }

    // Validation errors.

    pub fn error_no_path(self) -> &'static str {
        match self {
            Self::English => "Select the source folder",
            Self::Italiano => "Seleziona la cartella del codice sorgente",
            Self::Shqip => "Zgjidh dosjen burimore",
            Self::Spanish => "Selecciona la carpeta del código fuente",
            Self::French => "Sélectionnez le dossier du code source",
            Self::Portuguese => "Selecione a pasta do código-fonte",
            Self::Russian => "Выберите папку с исходным кодом",
            Self::Polish => "Wybierz folder z kodem źródłowym",
            Self::Ukrainian => "Виберіть теку з вихідним кодом",
            Self::Turkish => "Kaynak kod klasörünü seçin",
            Self::Greek => "Επιλέξτε τον φάκελο πηγαίου κώδικα",
            Self::Hindi => "स्रोत कोड फ़ोल्डर चुनें",
            Self::Chinese => "选择源代码文件夹",
            Self::Swedish => "Välj källkodsmappen",
        }
    }

    pub fn error_no_executable(self) -> &'static str {
        match self {
            Self::English => "Enter a worker executable, such as @php.",
            Self::Italiano => "Indica l'eseguibile del worker supervisor",
            Self::Shqip => "Jep ekzekutuesin e worker-it supervisor",
            Self::Spanish => "Indica el ejecutable del worker supervisor",
            Self::French => "Indiquez l'exécutable du worker supervisor",
            Self::Portuguese => "Indique o executável do worker supervisor",
            Self::Russian => "Укажите исполняемый файл воркера supervisor",
            Self::Polish => "Podaj plik wykonywalny workera supervisor",
            Self::Ukrainian => "Укажіть виконуваний файл воркера supervisor",
            Self::Turkish => "Supervisor worker yürütülebilir dosyasını belirtin",
            Self::Greek => "Δώστε το εκτελέσιμο του worker supervisor",
            Self::Hindi => "supervisor वर्कर की निष्पादन योग्य फ़ाइल दें",
            Self::Chinese => "提供 supervisor worker 可执行文件",
            Self::Swedish => "Ange workerns körbara fil för supervisor",
        }
    }

    // Folder picker.

    pub fn picker_title(self) -> &'static str {
        match self {
            Self::English => "Select the source folder",
            Self::Italiano => "Seleziona la cartella sorgente",
            Self::Shqip => "Zgjidh dosjen burimore",
            Self::Spanish => "Selecciona la carpeta de origen",
            Self::French => "Sélectionnez le dossier source",
            Self::Portuguese => "Selecione a pasta de origem",
            Self::Russian => "Выберите папку с исходным кодом",
            Self::Polish => "Wybierz folder źródłowy",
            Self::Ukrainian => "Виберіть теку з вихідним кодом",
            Self::Turkish => "Kaynak klasörünü seçin",
            Self::Greek => "Επιλέξτε τον φάκελο πηγαίου κώδικα",
            Self::Hindi => "स्रोत फ़ोल्डर चुनें",
            Self::Chinese => "选择源文件夹",
            Self::Swedish => "Välj källkodsmappen",
        }
    }

    pub fn picker_parent(self) -> &'static str {
        match self {
            Self::English => "Parent folder",
            Self::Italiano => "Cartella superiore",
            Self::Shqip => "Dosja prind",
            Self::Spanish => "Carpeta superior",
            Self::French => "Dossier parent",
            Self::Portuguese => "Pasta superior",
            Self::Russian => "Родительская папка",
            Self::Polish => "Folder nadrzędny",
            Self::Ukrainian => "Батьківська тека",
            Self::Turkish => "Üst klasör",
            Self::Greek => "Γονικός φάκελος",
            Self::Hindi => "मूल फ़ोल्डर",
            Self::Chinese => "上级文件夹",
            Self::Swedish => "Överordnad mapp",
        }
    }

    pub fn picker_home(self) -> &'static str {
        match self {
            Self::English
            | Self::Italiano
            | Self::Shqip
            | Self::Spanish
            | Self::French
            | Self::Portuguese
            | Self::Russian
            | Self::Polish
            | Self::Ukrainian
            | Self::Turkish
            | Self::Greek
            | Self::Hindi
            | Self::Chinese
            | Self::Swedish => "Home",
        }
    }

    pub fn picker_empty(self) -> &'static str {
        match self {
            Self::English => "No subfolders.",
            Self::Italiano => "Nessuna sottocartella. Puoi selezionare questa cartella.",
            Self::Shqip => "Asnjë nëndosje. Mund të zgjedhësh këtë dosje.",
            Self::Spanish => "No hay subcarpetas. Puedes seleccionar esta carpeta.",
            Self::French => "Aucun sous-dossier. Vous pouvez sélectionner ce dossier.",
            Self::Portuguese => "Não há subpastas. Pode selecionar esta pasta.",
            Self::Russian => "Подпапок нет. Можно выбрать эту папку.",
            Self::Polish => "Brak podfolderów. Możesz wybrać ten folder.",
            Self::Ukrainian => "Підтек немає. Можна вибрати цю теку.",
            Self::Turkish => "Alt klasör yok. Bu klasörü seçebilirsiniz.",
            Self::Greek => "Δεν υπάρχουν υποφάκελοι. Μπορείτε να επιλέξετε αυτόν τον φάκελο.",
            Self::Hindi => "कोई उप-फ़ोल्डर नहीं। आप यह फ़ोल्डर चुन सकते हैं।",
            Self::Chinese => "没有子文件夹。可以选择此文件夹。",
            Self::Swedish => "Inga undermappar. Du kan välja den här mappen.",
        }
    }

    pub fn picker_open(self, name: &str) -> String {
        match self {
            Self::English => format!("Select or open folder: {name}"),
            Self::Italiano => format!("Seleziona o apri la cartella: {name}"),
            Self::Shqip => format!("Zgjidh ose hap dosjen: {name}"),
            Self::Spanish => format!("Seleccionar o abrir la carpeta: {name}"),
            Self::French => format!("Sélectionner ou ouvrir le dossier : {name}"),
            Self::Portuguese => format!("Selecionar ou abrir a pasta: {name}"),
            Self::Russian => format!("Выбрать или открыть папку: {name}"),
            Self::Polish => format!("Wybierz lub otwórz folder: {name}"),
            Self::Ukrainian => format!("Вибрати або відкрити теку: {name}"),
            Self::Turkish => format!("Klasörü seç veya aç: {name}"),
            Self::Greek => format!("Επιλογή ή άνοιγμα φακέλου: {name}"),
            Self::Hindi => format!("फ़ोल्डर चुनें या खोलें: {name}"),
            Self::Chinese => format!("选择或打开文件夹：{name}"),
            Self::Swedish => format!("Välj eller öppna mapp: {name}"),
        }
    }

    pub fn picker_use(self) -> &'static str {
        match self {
            Self::English => "Use this folder",
            Self::Italiano => "Usa questa cartella",
            Self::Shqip => "Përdor këtë dosje",
            Self::Spanish => "Usar esta carpeta",
            Self::French => "Utiliser ce dossier",
            Self::Portuguese => "Usar esta pasta",
            Self::Russian => "Использовать эту папку",
            Self::Polish => "Użyj tego folderu",
            Self::Ukrainian => "Використати цю теку",
            Self::Turkish => "Bu klasörü kullan",
            Self::Greek => "Χρήση αυτού του φακέλου",
            Self::Hindi => "यह फ़ोल्डर उपयोग करें",
            Self::Chinese => "使用此文件夹",
            Self::Swedish => "Använd den här mappen",
        }
    }

    pub fn picker_back(self) -> &'static str {
        match self {
            Self::English => "Back",
            Self::Italiano => "Indietro",
            Self::Shqip => "Prapa",
            Self::Spanish => "Atrás",
            Self::French => "Précédent",
            Self::Portuguese => "Voltar",
            Self::Russian | Self::Ukrainian => "Назад",
            Self::Polish => "Wstecz",
            Self::Turkish => "Geri",
            Self::Greek => "Πίσω",
            Self::Hindi => "वापस",
            Self::Chinese => "后退",
            Self::Swedish => "Tillbaka",
        }
    }

    pub fn picker_forward(self) -> &'static str {
        match self {
            Self::English => "Forward",
            Self::Italiano => "Avanti",
            Self::Shqip => "Përpara",
            Self::Spanish => "Adelante",
            Self::French => "Suivant",
            Self::Portuguese => "Avançar",
            Self::Russian => "Вперёд",
            Self::Polish => "Dalej",
            Self::Ukrainian => "Уперед",
            Self::Turkish => "İleri",
            Self::Greek => "Μπροστά",
            Self::Hindi => "आगे",
            Self::Chinese => "前进",
            Self::Swedish => "Framåt",
        }
    }

    pub fn picker_desktop(self) -> &'static str {
        match self {
            Self::English | Self::Shqip => "Desktop",
            Self::Italiano => "Scrivania",
            Self::Spanish => "Escritorio",
            Self::French => "Bureau",
            Self::Portuguese => "Ambiente de trabalho",
            Self::Russian => "Рабочий стол",
            Self::Polish => "Pulpit",
            Self::Ukrainian => "Робочий стіл",
            Self::Turkish => "Masaüstü",
            Self::Greek => "Επιφάνεια εργασίας",
            Self::Hindi => "डेस्कटॉप",
            Self::Chinese => "桌面",
            Self::Swedish => "Skrivbord",
        }
    }

    pub fn picker_documents(self) -> &'static str {
        match self {
            Self::English | Self::French => "Documents",
            Self::Italiano => "Documenti",
            Self::Shqip => "Dokumentet",
            Self::Spanish | Self::Portuguese => "Documentos",
            Self::Russian => "Документы",
            Self::Polish => "Dokumenty",
            Self::Ukrainian => "Документи",
            Self::Turkish => "Belgeler",
            Self::Greek => "Έγγραφα",
            Self::Hindi => "दस्तावेज़",
            Self::Chinese => "文档",
            Self::Swedish => "Dokument",
        }
    }

    pub fn picker_downloads(self) -> &'static str {
        match self {
            Self::English => "Downloads",
            Self::Italiano => "Download",
            Self::Shqip => "Shkarkimet",
            Self::Spanish => "Descargas",
            Self::French => "Téléchargements",
            Self::Portuguese => "Transferências",
            Self::Russian => "Загрузки",
            Self::Polish => "Pobrane",
            Self::Ukrainian => "Завантаження",
            Self::Turkish => "İndirilenler",
            Self::Greek => "Λήψεις",
            Self::Hindi => "डाउनलोड",
            Self::Chinese => "下载",
            Self::Swedish => "Hämtningar",
        }
    }

    // Remove dialog.

    pub fn delete_title(self) -> &'static str {
        match self {
            Self::English => "Remove project",
            Self::Italiano => "Elimina progetto",
            Self::Shqip => "Fshi projektin",
            Self::Spanish => "Eliminar proyecto",
            Self::French => "Supprimer le projet",
            Self::Portuguese => "Excluir projeto",
            Self::Russian => "Удалить проект",
            Self::Polish => "Usuń projekt",
            Self::Ukrainian => "Видалити проєкт",
            Self::Turkish => "Projeyi sil",
            Self::Greek => "Διαγραφή έργου",
            Self::Hindi => "प्रोजेक्ट हटाएँ",
            Self::Chinese => "删除项目",
            Self::Swedish => "Ta bort projekt",
        }
    }

    pub fn delete_body(self, name: &str) -> String {
        match self {
            Self::English => copy::remove_project_prompt(name),
            Self::Italiano => {
                format!(
                    "Eliminare {name} da Local Web? Se è attivo, viene prima fermato. La cartella sorgente e i dati del database restano. Il dominio locale e la configurazione del progetto vengono rimossi."
                )
            }
            Self::Shqip => {
                format!(
                    "Të fshihet {name} nga Local Web? Nëse është aktiv, ndalohet fillimisht. Dosja burimore dhe të dhënat e bazës ruhen. Domain-i lokal dhe konfigurimi i projektit hiqen."
                )
            }
            Self::Spanish => {
                format!(
                    "¿Eliminar {name} de Local Web? Si está activo, se detiene primero. La carpeta de origen y los datos de la base de datos se conservan. El dominio local y la configuración del proyecto se eliminan."
                )
            }
            Self::French => {
                format!(
                    "Supprimer {name} de Local Web ? S'il est actif, il est d'abord arrêté. Le dossier source et les données de la base sont conservés. Le domaine local et la configuration du projet sont supprimés."
                )
            }
            Self::Portuguese => {
                format!(
                    "Excluir {name} do Local Web? Se estiver ativo, ele é parado primeiro. A pasta de origem e os dados da base de dados são mantidos. O domínio local e a configuração do projeto são removidos."
                )
            }
            Self::Russian => {
                format!(
                    "Удалить {name} из Local Web? Если проект запущен, он сначала будет остановлен. Папка с исходниками и данные базы сохранятся. Локальный домен и конфигурация проекта будут удалены."
                )
            }
            Self::Polish => {
                format!(
                    "Usunąć {name} z Local Web? Jeśli projekt jest uruchomiony, zostanie najpierw zatrzymany. Folder źródłowy i dane bazy danych zostaną zachowane. Domena lokalna i konfiguracja projektu zostaną usunięte."
                )
            }
            Self::Ukrainian => {
                format!(
                    "Видалити {name} з Local Web? Якщо проєкт запущено, його буде спочатку зупинено. Тека з вихідним кодом і дані бази залишаться. Локальний домен і конфігурацію проєкту буде видалено."
                )
            }
            Self::Turkish => {
                format!(
                    "{name} projesi Local Web'den silinsin mi? Proje çalışıyorsa önce durdurulur. Kaynak klasör ve veritabanı verileri korunur. Yerel alan adı ve proje yapılandırması silinir."
                )
            }
            Self::Greek => {
                format!(
                    "Να διαγραφεί το {name} από το Local Web; Αν είναι ενεργό, σταματά πρώτα. Ο φάκελος πηγαίου κώδικα και τα δεδομένα της βάσης διατηρούνται. Ο τοπικός τομέας και η ρύθμιση του έργου διαγράφονται."
                )
            }
            Self::Hindi => {
                format!(
                    "{name} को Local Web से हटाएँ? यदि यह चल रहा है, तो पहले बंद किया जाएगा। स्रोत फ़ोल्डर और डेटाबेस डेटा सुरक्षित रहते हैं। स्थानीय डोमेन और प्रोजेक्ट कॉन्फ़िगरेशन हट जाते हैं।"
                )
            }
            Self::Chinese => {
                format!(
                    "从 Local Web 中删除 {name}？如果项目正在运行，会先停止。源文件夹和数据库数据会保留，本地域名和项目配置将被删除。"
                )
            }
            Self::Swedish => {
                format!(
                    "Ta bort {name} från Local Web? Om projektet är aktivt stoppas det först. Källkodsmappen och databasens data behålls. Den lokala domänen och projektkonfigurationen tas bort."
                )
            }
        }
    }

    pub fn delete_confirm(self) -> &'static str {
        self.delete_title()
    }

    // Notices.

    pub fn notice_setup(self) -> &'static str {
        match self {
            Self::English => "Setup complete",
            Self::Italiano => "Configurazione iniziale completata",
            Self::Shqip => "Konfigurimi fillestar u përfundua",
            Self::Spanish => "Configuración inicial completada",
            Self::French => "Configuration initiale terminée",
            Self::Portuguese => "Configuração inicial concluída",
            Self::Russian => "Первичная настройка завершена",
            Self::Polish => "Konfiguracja wstępna zakończona",
            Self::Ukrainian => "Початкове налаштування завершено",
            Self::Turkish => "İlk kurulum tamamlandı",
            Self::Greek => "Η αρχική ρύθμιση ολοκληρώθηκε",
            Self::Hindi => "प्रारंभिक सेटअप पूरा हुआ",
            Self::Chinese => "初始设置完成",
            Self::Swedish => "Den inledande konfigurationen är klar",
        }
    }

    pub fn notice_ca(self) -> &'static str {
        match self {
            Self::English => copy::HTTPS_TRUSTED,
            Self::Italiano => "CA HTTPS installata nel sistema",
            Self::Shqip => "CA HTTPS u instalua në sistem",
            Self::Spanish => "CA HTTPS instalada en el sistema",
            Self::French => "AC HTTPS installée sur le système",
            Self::Portuguese => "CA HTTPS instalada no sistema",
            Self::Russian => "CA HTTPS установлен в системе",
            Self::Polish => "CA HTTPS zainstalowany w systemie",
            Self::Ukrainian => "CA HTTPS встановлено в системі",
            Self::Turkish => "HTTPS CA sisteme yüklendi",
            Self::Greek => "Το CA HTTPS εγκαταστάθηκε στο σύστημα",
            Self::Hindi => "HTTPS CA सिस्टम पर इंस्टॉल हो गया",
            Self::Chinese => "HTTPS CA 已安装到系统",
            Self::Swedish => "HTTPS-CA installerat på systemet",
        }
    }

    pub fn notice_startup_timeout(self) -> &'static str {
        match self {
            Self::English => "Local Web did not become ready. Check its log and try Start again.",
            Self::Italiano => "Local Web non è pronto. Controlla il log e riprova ad avviarlo.",
            Self::Shqip => "Local Web nuk është gati. Kontrollo regjistrin dhe provo sërish Nis.",
            Self::Spanish => {
                "Local Web no está listo. Revisa el registro e intenta iniciarlo de nuevo."
            }
            Self::Portuguese => {
                "O Local Web não está pronto. Verifica o registo e tenta iniciar novamente."
            }
            Self::French => {
                "Local Web n’est pas prêt. Consultez le journal et réessayez de le démarrer."
            }
            Self::Russian => "Local Web не готов. Проверьте журнал и попробуйте запустить снова.",
            Self::Polish => {
                "Local Web nie jest gotowy. Sprawdź dziennik i spróbuj uruchomić ponownie."
            }
            Self::Ukrainian => {
                "Local Web не готовий. Перевірте журнал і спробуйте запустити знову."
            }
            Self::Turkish => {
                "Local Web hazır değil. Günlüğü kontrol edip yeniden başlatmayı deneyin."
            }
            Self::Greek => {
                "Το Local Web δεν είναι έτοιμο. Ελέγξτε το αρχείο καταγραφής και δοκιμάστε ξανά."
            }
            Self::Hindi => "Local Web तैयार नहीं है। लॉग देखें और फिर से शुरू करें।",
            Self::Chinese => "Local Web 尚未就绪。请检查日志并尝试重新启动。",
            Self::Swedish => "Local Web är inte redo. Kontrollera loggen och försök starta igen.",
        }
    }

    pub fn notice_started(self) -> &'static str {
        match self {
            Self::English => copy::LOCALWEB_STARTED,
            Self::Italiano => "Local Web è stato avviato",
            Self::Shqip => "Local Web u nis",
            Self::Spanish | Self::Portuguese => "Local Web iniciado",
            Self::French => "Local Web démarré",
            Self::Russian => "Local Web запущен",
            Self::Polish => "Local Web uruchomiony",
            Self::Ukrainian => "Local Web запущено",
            Self::Turkish => "Local Web başlatıldı",
            Self::Greek => "Το Local Web ξεκίνησε",
            Self::Hindi => "Local Web शुरू हो गया",
            Self::Chinese => "Local Web 已启动",
            Self::Swedish => "Local Web startat",
        }
    }

    pub fn notice_hosts(self) -> &'static str {
        match self {
            Self::English => copy::DOMAINS_SYNCED,
            Self::Italiano => "Domini locali sincronizzati",
            Self::Shqip => "Domain-et lokale u sinkronizuan",
            Self::Spanish => "Dominios locales sincronizados",
            Self::French => "Domaines locaux synchronisés",
            Self::Portuguese => "Domínios locais sincronizados",
            Self::Russian => "Локальные домены синхронизированы",
            Self::Polish => "Domeny lokalne zsynchronizowane",
            Self::Ukrainian => "Локальні домени синхронізовано",
            Self::Turkish => "Yerel alan adları eşitlendi",
            Self::Greek => "Οι τοπικοί τομείς συγχρονίστηκαν",
            Self::Hindi => "स्थानीय डोमेन सिंक हो गए",
            Self::Chinese => "本地域名已同步",
            Self::Swedish => "Lokala domäner synkroniserade",
        }
    }

    pub fn notice_project_added(self, name: &str) -> String {
        match self {
            Self::English => format!("{name} added. Syncing its domain…"),
            Self::Italiano => {
                format!("Progetto {name} aggiunto. Sincronizzo il dominio locale…")
            }
            Self::Shqip => {
                format!("Projekti {name} u shtua. Duke sinkronizuar domain-in lokal…")
            }
            Self::Spanish => {
                format!("Proyecto {name} añadido. Sincronizando el dominio local…")
            }
            Self::French => format!("Projet {name} ajouté. Synchronisation du domaine local…"),
            Self::Portuguese => {
                format!("Projeto {name} adicionado. A sincronizar o domínio local…")
            }
            Self::Russian => {
                format!("Проект {name} добавлен. Синхронизация локального домена…")
            }
            Self::Polish => {
                format!("Projekt {name} dodany. Synchronizowanie domeny lokalnej…")
            }
            Self::Ukrainian => {
                format!("Проєкт {name} додано. Синхронізація локального домену…")
            }
            Self::Turkish => format!("{name} projesi eklendi. Yerel alan adı eşitleniyor…"),
            Self::Greek => {
                format!("Το έργο {name} προστέθηκε. Συγχρονισμός του τοπικού τομέα…")
            }
            Self::Hindi => {
                format!("प्रोजेक्ट {name} जोड़ा गया। स्थानीय डोमेन सिंक हो रहा है…")
            }
            Self::Chinese => format!("项目 {name} 已添加。正在同步本地域名…"),
            Self::Swedish => {
                format!("Projektet {name} har lagts till. Synkroniserar den lokala domänen…")
            }
        }
    }

    pub fn notice_project_updated(self, name: &str) -> String {
        match self {
            Self::English => format!("{name} settings saved."),
            Self::Italiano => format!("Impostazioni aggiornate per {name}."),
            Self::Shqip => format!("Cilësimet u përditësuan për {name}."),
            Self::Spanish => format!("Ajustes actualizados para {name}."),
            Self::French => format!("Réglages mis à jour pour {name}."),
            Self::Portuguese => format!("Definições atualizadas para {name}."),
            Self::Russian => format!("Настройки обновлены для {name}."),
            Self::Polish => format!("Zaktualizowano ustawienia dla {name}."),
            Self::Ukrainian => format!("Налаштування оновлено для {name}."),
            Self::Turkish => format!("{name} için ayarlar güncellendi."),
            Self::Greek => format!("Οι ρυθμίσεις ενημερώθηκαν για {name}."),
            Self::Hindi => format!("{name} की सेटिंग्स अपडेट हुईं।"),
            Self::Chinese => format!("{name} 的设置已更新。"),
            Self::Swedish => format!("Inställningarna för {name} har uppdaterats."),
        }
    }

    pub fn notice_unexpected(self, detail: &str) -> String {
        match self {
            Self::English => format!("{}: {detail}", copy::UNEXPECTED_RESPONSE),
            Self::Italiano => format!("Risposta inattesa da Local Web: {detail}"),
            Self::Shqip => format!("Përgjigje e papritur nga Local Web: {detail}"),
            Self::Spanish => format!("Respuesta inesperada de Local Web: {detail}"),
            Self::French => format!("Réponse inattendue de Local Web : {detail}"),
            Self::Portuguese => format!("Resposta inesperada do Local Web: {detail}"),
            Self::Russian => format!("Неожиданный ответ Local Web: {detail}"),
            Self::Polish => format!("Nieoczekiwana odpowiedź Local Web: {detail}"),
            Self::Ukrainian => format!("Неочікувана відповідь Local Web: {detail}"),
            Self::Turkish => format!("Local Web'den beklenmeyen yanıt: {detail}"),
            Self::Greek => format!("Απροσδόκητη απάντηση από το Local Web: {detail}"),
            Self::Hindi => format!("Local Web से अप्रत्याशित प्रतिक्रिया: {detail}"),
            Self::Chinese => format!("Local Web 返回了意外响应：{detail}"),
            Self::Swedish => format!("Oväntat svar från Local Web: {detail}"),
        }
    }

    pub fn notice_browser(self, error: &str) -> String {
        match self {
            Self::English => format!("Couldn't open the browser: {error}"),
            Self::Italiano => format!("Impossibile aprire il browser: {error}"),
            Self::Shqip => format!("Nuk hapet dot shfletuesi: {error}"),
            Self::Spanish => format!("No se puede abrir el navegador: {error}"),
            Self::French => format!("Impossible d'ouvrir le navigateur : {error}"),
            Self::Portuguese => format!("Não é possível abrir o navegador: {error}"),
            Self::Russian => format!("Не удалось открыть браузер: {error}"),
            Self::Polish => format!("Nie można otworzyć przeglądarki: {error}"),
            Self::Ukrainian => format!("Не вдалося відкрити браузер: {error}"),
            Self::Turkish => format!("Tarayıcı açılamıyor: {error}"),
            Self::Greek => {
                format!("Δεν είναι δυνατό το άνοιγμα του προγράμματος περιήγησης: {error}")
            }
            Self::Hindi => format!("ब्राउज़र नहीं खोल सकते: {error}"),
            Self::Chinese => format!("无法打开浏览器：{error}"),
            Self::Swedish => format!("Kan inte öppna webbläsaren: {error}"),
        }
    }

    // Value labels.

    pub fn profile_name(self, profile: Profile) -> &'static str {
        match profile {
            Profile::GenericPhp => match self {
                Self::English => "Generic PHP",
                Self::Italiano => "PHP generico",
                Self::Shqip => "PHP e përgjithshme",
                Self::Spanish | Self::Portuguese => "PHP genérico",
                Self::French => "PHP générique",
                Self::Russian => "Обычный PHP",
                Self::Polish => "Ogólny PHP",
                Self::Ukrainian => "Звичайний PHP",
                Self::Turkish => "Genel PHP",
                Self::Greek => "Γενική PHP",
                Self::Hindi => "सामान्य PHP",
                Self::Chinese => "通用 PHP",
                Self::Swedish => "Generisk PHP",
            },
            Profile::Laravel => "Laravel",
            Profile::Symfony => "Symfony",
            Profile::Drupal => "Drupal",
            Profile::Wordpress => "WordPress",
            Profile::ProcessWire => "ProcessWire",
        }
    }

    pub fn database_name(self, database: Database) -> &'static str {
        match database {
            Database::None => match self {
                Self::English => "No database",
                Self::Italiano => "Nessun database",
                Self::Shqip => "Asnjë bazë të dhënash",
                Self::Spanish => "Sin base de datos",
                Self::French => "Aucune base de données",
                Self::Portuguese => "Sem base de dados",
                Self::Russian => "Без базы данных",
                Self::Polish => "Bez bazy danych",
                Self::Ukrainian => "Без бази даних",
                Self::Turkish => "Veritabanı yok",
                Self::Greek => "Χωρίς βάση δεδομένων",
                Self::Hindi => "कोई डेटाबेस नहीं",
                Self::Chinese => "无数据库",
                Self::Swedish => "Ingen databas",
            },
            Database::Mariadb => "MariaDB",
            Database::Mysql => "MySQL",
            Database::Postgres => "PostgreSQL",
            Database::Sqlite => "SQLite",
        }
    }

    pub fn cache_name(self, cache: Cache) -> &'static str {
        match cache {
            Cache::None => match self {
                Self::English => "No cache",
                Self::Italiano => "Nessuna cache",
                Self::Shqip => "Asnjë cache",
                Self::Spanish => "Sin caché",
                Self::French => "Aucun cache",
                Self::Portuguese => "Sem cache",
                Self::Russian => "Без кэша",
                Self::Polish => "Bez cache",
                Self::Ukrainian => "Без кешу",
                Self::Turkish => "Önbellek yok",
                Self::Greek => "Χωρίς cache",
                Self::Hindi => "कोई कैश नहीं",
                Self::Chinese => "无缓存",
                Self::Swedish => "Ingen cache",
            },
            Cache::Redis => "Redis",
            Cache::Memcached => match self {
                Self::English => "Memcached (unavailable)",
                Self::Italiano => "Memcached (non disponibile)",
                Self::Shqip => "Memcached (i padisponueshëm)",
                Self::Spanish => "Memcached (no disponible)",
                Self::French => "Memcached (indisponible)",
                Self::Portuguese => "Memcached (indisponível)",
                Self::Russian => "Memcached (недоступен)",
                Self::Polish => "Memcached (niedostępny)",
                Self::Ukrainian => "Memcached (недоступний)",
                Self::Turkish => "Memcached (kullanılamıyor)",
                Self::Greek => "Memcached (μη διαθέσιμο)",
                Self::Hindi => "Memcached (अनुपलब्ध)",
                Self::Chinese => "Memcached（不可用）",
                Self::Swedish => "Memcached (otillgänglig)",
            },
        }
    }

    pub fn checking_status(self) -> &'static str {
        match self {
            Self::English => "Checking status…",
            Self::Italiano => "Verifica stato…",
            Self::Shqip => "Duke kontrolluar statusin…",
            Self::Spanish => "Comprobando estado…",
            Self::French => "Vérification de l'état…",
            Self::Portuguese => "A verificar o estado…",
            Self::Russian => "Проверка состояния…",
            Self::Polish => "Sprawdzanie stanu…",
            Self::Ukrainian => "Перевірка стану…",
            Self::Turkish => "Durum denetleniyor…",
            Self::Greek => "Έλεγχος κατάστασης…",
            Self::Hindi => "स्थिति जाँची जा रही है…",
            Self::Chinese => "正在检查状态…",
            Self::Swedish => "Kontrollerar status…",
        }
    }
    pub fn daemon_unavailable(self) -> &'static str {
        match self {
            Self::English => "Local Web unavailable",
            Self::Italiano => "Local Web non disponibile",
            Self::Shqip => "Local Web i padisponueshëm",
            Self::Spanish => "Local Web no disponible",
            Self::French => "Local Web indisponible",
            Self::Portuguese => "Local Web indisponível",
            Self::Russian => "Local Web недоступен",
            Self::Polish => "Local Web niedostępny",
            Self::Ukrainian => "Local Web недоступний",
            Self::Turkish => "Local Web kullanılamıyor",
            Self::Greek => "Το Local Web δεν είναι διαθέσιμο",
            Self::Hindi => "Local Web उपलब्ध नहीं",
            Self::Chinese => "Local Web 不可用",
            Self::Swedish => "Local Web inte tillgängligt",
        }
    }
    pub fn loading_projects(self) -> &'static str {
        match self {
            Self::English => "Loading projects…",
            Self::Italiano => "Caricamento progetti…",
            Self::Shqip => "Duke ngarkuar projektet…",
            Self::Spanish => "Cargando proyectos…",
            Self::French => "Chargement des projets…",
            Self::Portuguese => "A carregar projetos…",
            Self::Russian => "Загрузка проектов…",
            Self::Polish => "Wczytywanie projektów…",
            Self::Ukrainian => "Завантаження проєктів…",
            Self::Turkish => "Projeler yükleniyor…",
            Self::Greek => "Φόρτωση έργων…",
            Self::Hindi => "प्रोजेक्ट लोड हो रहे हैं…",
            Self::Chinese => "正在加载项目…",
            Self::Swedish => "Laddar projekt…",
        }
    }
    pub fn last_known_state(self) -> &'static str {
        match self {
            Self::English => "Last known state",
            Self::Italiano => "Ultimo stato noto",
            Self::Shqip => "Statusi i fundit i njohur",
            Self::Spanish => "Último estado conocido",
            Self::French => "Dernier état connu",
            Self::Portuguese => "Último estado conhecido",
            Self::Russian => "Последнее известное состояние",
            Self::Polish => "Ostatni znany stan",
            Self::Ukrainian => "Останній відомий стан",
            Self::Turkish => "Son bilinen durum",
            Self::Greek => "Τελευταία γνωστή κατάσταση",
            Self::Hindi => "अंतिम ज्ञात स्थिति",
            Self::Chinese => "最后已知状态",
            Self::Swedish => "Senast kända status",
        }
    }
    pub fn refresh(self) -> &'static str {
        match self {
            Self::English => "Refresh status",
            Self::Italiano => "Aggiorna stato",
            Self::Shqip => "Rifresko statusin",
            Self::Spanish => "Actualizar estado",
            Self::French => "Actualiser l'état",
            Self::Portuguese => "Atualizar estado",
            Self::Russian => "Обновить состояние",
            Self::Polish => "Odśwież stan",
            Self::Ukrainian => "Оновити стан",
            Self::Turkish => "Durumu yenile",
            Self::Greek => "Ανανέωση κατάστασης",
            Self::Hindi => "स्थिति रीफ़्रेश करें",
            Self::Chinese => "刷新状态",
            Self::Swedish => "Uppdatera status",
        }
    }
    pub fn sync_domains(self) -> &'static str {
        match self {
            Self::English => "Sync local domains",
            Self::Italiano => "Sincronizza domini locali",
            Self::Shqip => "Sinkronizo domain-et lokale",
            Self::Spanish => "Sincronizar dominios locales",
            Self::French => "Synchroniser les domaines locaux",
            Self::Portuguese => "Sincronizar domínios locais",
            Self::Russian => "Синхронизировать локальные домены",
            Self::Polish => "Synchronizuj domeny lokalne",
            Self::Ukrainian => "Синхронізувати локальні домени",
            Self::Turkish => "Yerel alan adlarını eşitle",
            Self::Greek => "Συγχρονισμός τοπικών τομέων",
            Self::Hindi => "स्थानीय डोमेन सिंक करें",
            Self::Chinese => "同步本地域名",
            Self::Swedish => "Synkronisera lokala domäner",
        }
    }
    pub fn repair_setup(self) -> &'static str {
        match self {
            Self::English => "Repair setup",
            Self::Italiano => "Ripristina configurazione",
            Self::Shqip => "Riparo konfigurimin",
            Self::Spanish => "Reparar configuración",
            Self::French => "Réparer la configuration",
            Self::Portuguese => "Reparar configuração",
            Self::Russian => "Восстановить настройку",
            Self::Polish => "Napraw konfigurację",
            Self::Ukrainian => "Відновити налаштування",
            Self::Turkish => "Kurulumu onar",
            Self::Greek => "Επιδιόρθωση ρύθμισης",
            Self::Hindi => "सेटअप ठीक करें",
            Self::Chinese => "修复设置",
            Self::Swedish => "Reparera konfigurationen",
        }
    }
    pub fn technical_details(self) -> &'static str {
        match self {
            Self::English => "Technical details",
            Self::Italiano => "Dettagli tecnici",
            Self::Shqip => "Hollësi teknike",
            Self::Spanish => "Detalles técnicos",
            Self::French => "Détails techniques",
            Self::Portuguese => "Detalhes técnicos",
            Self::Russian => "Технические подробности",
            Self::Polish => "Szczegóły techniczne",
            Self::Ukrainian => "Технічні подробиці",
            Self::Turkish => "Teknik ayrıntılar",
            Self::Greek => "Τεχνικές λεπτομέρειες",
            Self::Hindi => "तकनीकी विवरण",
            Self::Chinese => "技术细节",
            Self::Swedish => "Tekniska detaljer",
        }
    }
    pub fn maintenance_title(self) -> &'static str {
        match self {
            Self::English | Self::French => "Maintenance",
            Self::Italiano => "Manutenzione",
            Self::Shqip => "Mirëmbajtja",
            Self::Spanish => "Mantenimiento",
            Self::Portuguese => "Manutenção",
            Self::Russian => "Обслуживание",
            Self::Polish => "Konserwacja",
            Self::Ukrainian => "Обслуговування",
            Self::Turkish => "Bakım",
            Self::Greek => "Συντήρηση",
            Self::Hindi => "रखरखाव",
            Self::Chinese => "维护",
            Self::Swedish => "Underhåll",
        }
    }

    pub fn maintenance_body(self) -> &'static str {
        match self {
            Self::English => "Refresh projects, sync domains or repair setup.",
            Self::Italiano => {
                "Aggiorna i dati dei progetti, sincronizza i domini locali o ripara la configurazione di Local Web."
            }
            Self::Shqip => {
                "Rifresko të dhënat e projekteve, sinkronizo domenët lokale ose riparo konfigurimin e Local Web."
            }
            Self::Spanish => {
                "Actualiza los datos de los proyectos, sincroniza los dominios locales o repara la configuración de Local Web."
            }
            Self::French => {
                "Actualisez les données des projets, synchronisez les domaines locaux ou réparez la configuration de Local Web."
            }
            Self::Portuguese => {
                "Atualize os dados dos projetos, sincronize os domínios locais ou repare a configuração do Local Web."
            }
            Self::Russian => {
                "Обновите данные проектов, синхронизируйте локальные домены или восстановите настройку Local Web."
            }
            Self::Polish => {
                "Odśwież dane projektów, zsynchronizuj domeny lokalne lub napraw konfigurację Local Web."
            }
            Self::Ukrainian => {
                "Оновіть дані проєктів, синхронізуйте локальні домени або відновіть налаштування Local Web."
            }
            Self::Turkish => {
                "Proje verilerini yenileyin, yerel alan adlarını eşitleyin veya Local Web kurulumunu onarın."
            }
            Self::Greek => {
                "Ανανεώστε τα δεδομένα των έργων, συγχρονίστε τους τοπικούς τομείς ή επιδιορθώστε τη ρύθμιση του Local Web."
            }
            Self::Hindi => "प्रोजेक्ट डेटा रीफ़्रेश करें, स्थानीय डोमेन सिंक करें या Local Web सेटअप ठीक करें।",
            Self::Chinese => "刷新项目数据、同步本地域名或修复 Local Web 设置。",
            Self::Swedish => {
                "Uppdatera projektdata, synkronisera lokala domäner eller reparera Local Web-konfigurationen."
            }
        }
    }

    pub fn settings_mcp_title(self) -> &'static str {
        match self {
            Self::English => "AI assistants",
            Self::Italiano => "MCP per assistenti AI",
            Self::Shqip => "MCP për asistentët AI",
            Self::Spanish => "MCP para asistentes de IA",
            Self::French => "MCP pour les assistants IA",
            Self::Portuguese => "MCP para assistentes de IA",
            Self::Russian => "MCP для ИИ-ассистентов",
            Self::Polish => "MCP dla asystentów AI",
            Self::Ukrainian => "MCP для ШІ-асистентів",
            Self::Turkish => "Yapay zekâ asistanları için MCP",
            Self::Greek => "MCP για βοηθούς AI",
            Self::Hindi => "AI सहायकों के लिए MCP",
            Self::Chinese => "面向 AI 助手的 MCP",
            Self::Swedish => "MCP för AI-assistenter",
        }
    }

    pub fn settings_mcp_body(self) -> &'static str {
        match self {
            Self::English => "Manage projects with Claude, Cursor or another MCP client.",
            Self::Italiano => {
                "Collega Claude Desktop, Cursor o un altro client MCP per gestire i progetti da una conversazione."
            }
            Self::Shqip => {
                "Lidh Claude Desktop, Cursor o një klient tjetër MCP për të menaxhuar projektet nga një bisedë."
            }
            Self::Spanish => {
                "Conecta Claude Desktop, Cursor u otro cliente MCP para gestionar proyectos desde una conversación."
            }
            Self::French => {
                "Connectez Claude Desktop, Cursor ou un autre client MCP pour gérer les projets depuis une conversation."
            }
            Self::Portuguese => {
                "Ligue o Claude Desktop, o Cursor ou outro cliente MCP para gerir projetos a partir de uma conversa."
            }
            Self::Russian => {
                "Подключите Claude Desktop, Cursor или другой MCP-клиент, чтобы управлять проектами из диалога."
            }
            Self::Polish => {
                "Połącz Claude Desktop, Cursor lub innego klienta MCP, aby zarządzać projektami z poziomu rozmowy."
            }
            Self::Ukrainian => {
                "Підключте Claude Desktop, Cursor або інший MCP-клієнт, щоб керувати проєктами з розмови."
            }
            Self::Turkish => {
                "Projeleri bir sohbetten yönetmek için Claude Desktop, Cursor veya başka bir MCP istemcisini bağlayın."
            }
            Self::Greek => {
                "Συνδέστε το Claude Desktop, το Cursor ή άλλο πρόγραμμα-πελάτη MCP για διαχείριση έργων από μια συνομιλία."
            }
            Self::Hindi => {
                "बातचीत से प्रोजेक्ट प्रबंधित करने के लिए Claude Desktop, Cursor या किसी अन्य MCP क्लाइंट को जोड़ें।"
            }
            Self::Chinese => {
                "连接 Claude Desktop、Cursor 或其他 MCP 客户端，即可通过对话管理项目。"
            }
            Self::Swedish => {
                "Anslut Claude Desktop, Cursor eller en annan MCP-klient för att hantera projekt från en konversation."
            }
        }
    }

    pub fn settings_mcp_missing(self) -> &'static str {
        match self {
            Self::English => {
                "MCP server not found. Reinstall Local Web or add localweb-mcp to PATH."
            }
            Self::Italiano => {
                "Il binario localweb-mcp non è stato trovato. Installa il pacchetto Local Web o aggiungilo al PATH."
            }
            Self::Shqip => {
                "Binari localweb-mcp nuk u gjet. Instalo paketën Local Web ose shtoje në PATH."
            }
            Self::Spanish => {
                "No se encontró el binario localweb-mcp. Instala el paquete Local Web o añádelo al PATH."
            }
            Self::French => {
                "Le binaire localweb-mcp est introuvable. Installez le paquet Local Web ou ajoutez-le au PATH."
            }
            Self::Portuguese => {
                "O binário localweb-mcp não foi encontrado. Instale o pacote Local Web ou adicione-o ao PATH."
            }
            Self::Russian => {
                "Двоичный файл localweb-mcp не найден. Установите пакет Local Web или добавьте его в PATH."
            }
            Self::Polish => {
                "Nie znaleziono pliku localweb-mcp. Zainstaluj pakiet Local Web lub dodaj go do PATH."
            }
            Self::Ukrainian => {
                "Двійковий файл localweb-mcp не знайдено. Встановіть пакет Local Web або додайте його до PATH."
            }
            Self::Turkish => {
                "localweb-mcp ikili dosyası bulunamadı. Local Web paketini kurun veya PATH'e ekleyin."
            }
            Self::Greek => {
                "Το εκτελέσιμο localweb-mcp δεν βρέθηκε. Εγκαταστήστε το πακέτο Local Web ή προσθέστε το στο PATH."
            }
            Self::Hindi => "localweb-mcp बाइनरी नहीं मिली। Local Web पैकेज इंस्टॉल करें या इसे PATH में जोड़ें।",
            Self::Chinese => {
                "未找到 localweb-mcp 可执行文件。请安装 Local Web 软件包或将其加入 PATH。"
            }
            Self::Swedish => {
                "Binärfilen localweb-mcp hittades inte. Installera Local Web-paketet eller lägg till den i PATH."
            }
        }
    }

    pub fn settings_copy_mcp(self) -> &'static str {
        match self {
            Self::English => "Copy configuration",
            Self::Italiano => "Copia configurazione",
            Self::Shqip => "Kopjo konfigurimin",
            Self::Spanish => "Copiar configuración",
            Self::French => "Copier la configuration",
            Self::Portuguese => "Copiar configuração",
            Self::Russian => "Скопировать конфигурацию",
            Self::Polish => "Kopiuj konfigurację",
            Self::Ukrainian => "Копіювати конфігурацію",
            Self::Turkish => "Yapılandırmayı kopyala",
            Self::Greek => "Αντιγραφή ρύθμισης",
            Self::Hindi => "कॉन्फ़िगरेशन कॉपी करें",
            Self::Chinese => "复制配置",
            Self::Swedish => "Kopiera konfiguration",
        }
    }

    pub fn settings_copied(self) -> &'static str {
        match self {
            Self::English => "Configuration copied",
            Self::Italiano => "Configurazione MCP copiata.",
            Self::Shqip => "Konfigurimi MCP u kopjua.",
            Self::Spanish => "Configuración MCP copiada.",
            Self::French => "Configuration MCP copiée.",
            Self::Portuguese => "Configuração MCP copiada.",
            Self::Russian => "Конфигурация MCP скопирована.",
            Self::Polish => "Skopiowano konfigurację MCP.",
            Self::Ukrainian => "Конфігурацію MCP скопійовано.",
            Self::Turkish => "MCP yapılandırması kopyalandı.",
            Self::Greek => "Η ρύθμιση MCP αντιγράφηκε.",
            Self::Hindi => "MCP कॉन्फ़िगरेशन कॉपी हो गया।",
            Self::Chinese => "MCP 配置已复制。",
            Self::Swedish => "MCP-konfigurationen kopierades.",
        }
    }

    pub fn settings_environment_title(self) -> &'static str {
        match self {
            Self::English => "Environment",
            Self::Italiano | Self::Portuguese => "Ambiente",
            Self::Shqip => "Mjedisi",
            Self::Spanish => "Entorno",
            Self::French => "Environnement",
            Self::Russian => "Окружение",
            Self::Polish => "Środowisko",
            Self::Ukrainian => "Середовище",
            Self::Turkish => "Ortam",
            Self::Greek => "Περιβάλλον",
            Self::Hindi => "वातावरण",
            Self::Chinese => "环境",
            Self::Swedish => "Miljö",
        }
    }

    pub fn settings_domain_suffix(self) -> &'static str {
        match self {
            Self::English => "Domain suffix",
            Self::Italiano => "Suffisso dominio",
            Self::Shqip => "Prapashtesa e domenit",
            Self::Spanish => "Sufijo de dominio",
            Self::French => "Suffixe de domaine",
            Self::Portuguese => "Sufixo de domínio",
            Self::Russian => "Суффикс домена",
            Self::Polish => "Przyrostek domeny",
            Self::Ukrainian => "Суфікс домену",
            Self::Turkish => "Alan adı son eki",
            Self::Greek => "Επίθημα τομέα",
            Self::Hindi => "डोमेन सफ़िक्स",
            Self::Chinese => "域名后缀",
            Self::Swedish => "Domänsuffix",
        }
    }

    pub fn settings_example_url(self) -> &'static str {
        match self {
            Self::English => "Example URL",
            Self::Italiano => "URL di esempio",
            Self::Shqip => "URL shembull",
            Self::Spanish => "URL de ejemplo",
            Self::French => "URL d'exemple",
            Self::Portuguese => "URL de exemplo",
            Self::Russian => "Пример URL",
            Self::Polish => "Przykładowy URL",
            Self::Ukrainian => "Приклад URL",
            Self::Turkish => "Örnek URL",
            Self::Greek => "Δείγμα URL",
            Self::Hindi => "उदाहरण URL",
            Self::Chinese => "示例 URL",
            Self::Swedish => "Exempel-URL",
        }
    }

    pub fn settings_defaults(self) -> &'static str {
        match self {
            Self::English => "Project defaults",
            Self::Italiano => "Valori predefiniti progetto",
            Self::Shqip => "Parazgjedhjet e projektit",
            Self::Spanish => "Valores predeterminados",
            Self::French => "Valeurs par défaut",
            Self::Portuguese => "Predefinições do projeto",
            Self::Russian => "Параметры проекта по умолчанию",
            Self::Polish => "Domyślne ustawienia projektu",
            Self::Ukrainian => "Типові налаштування проєкту",
            Self::Turkish => "Proje varsayılanları",
            Self::Greek => "Προεπιλογές έργου",
            Self::Hindi => "प्रोजेक्ट डिफ़ॉल्ट",
            Self::Chinese => "项目默认值",
            Self::Swedish => "Projektstandard",
        }
    }

    pub fn settings_config_folder(self) -> &'static str {
        match self {
            Self::English => "Configuration folder",
            Self::Italiano => "Cartella di configurazione",
            Self::Shqip => "Folderi i konfigurimit",
            Self::Spanish => "Carpeta de configuración",
            Self::French => "Dossier de configuration",
            Self::Portuguese => "Pasta de configuração",
            Self::Russian => "Папка конфигурации",
            Self::Polish => "Folder konfiguracji",
            Self::Ukrainian => "Тека конфігурації",
            Self::Turkish => "Yapılandırma klasörü",
            Self::Greek => "Φάκελος ρύθμισης",
            Self::Hindi => "कॉन्फ़िगरेशन फ़ोल्डर",
            Self::Chinese => "配置文件夹",
            Self::Swedish => "Konfigurationsmapp",
        }
    }

    pub fn settings_read_only(self) -> &'static str {
        match self {
            Self::English => "Edit config.toml, then restart Local Web to apply changes.",
            Self::Italiano => {
                "Letto da config.toml. Modifica il file e riavvia Local Web per applicare le modifiche."
            }
            Self::Shqip => {
                "Lexohet nga config.toml. Ndrysho skedarin dhe rinis Local Web për t'i aplikuar ndryshimet."
            }
            Self::Spanish => {
                "Se lee de config.toml. Edita el archivo y reinicia Local Web para aplicar los cambios."
            }
            Self::French => {
                "Lu depuis config.toml. Modifiez le fichier et redémarrez Local Web pour appliquer les changements."
            }
            Self::Portuguese => {
                "Lido de config.toml. Edite o ficheiro e reinicie o Local Web para aplicar as alterações."
            }
            Self::Russian => {
                "Читается из config.toml. Измените файл и перезапустите Local Web, чтобы применить изменения."
            }
            Self::Polish => {
                "Odczytywane z config.toml. Edytuj plik i uruchom ponownie Local Web, aby zastosować zmiany."
            }
            Self::Ukrainian => {
                "Читається з config.toml. Змініть файл і перезапустіть Local Web, щоб застосувати зміни."
            }
            Self::Turkish => {
                "config.toml dosyasından okunur. Değişiklikleri uygulamak için dosyayı düzenleyip Local Web'i yeniden başlatın."
            }
            Self::Greek => {
                "Διαβάζεται από το config.toml. Επεξεργαστείτε το αρχείο και επανεκκινήστε το Local Web για να εφαρμοστούν οι αλλαγές."
            }
            Self::Hindi => {
                "config.toml से पढ़ा जाता है। बदलाव लागू करने के लिए फ़ाइल संपादित करें और Local Web को पुनः आरंभ करें।"
            }
            Self::Chinese => "读取自 config.toml。编辑该文件并重启 Local Web 以应用更改。",
            Self::Swedish => {
                "Läses från config.toml. Redigera filen och starta om Local Web för att tillämpa ändringarna."
            }
        }
    }

    pub fn check_form(self) -> &'static str {
        match self {
            Self::English => "Check the project settings",
            Self::Italiano => "Controlla i dati del progetto",
            Self::Shqip => "Kontrollo cilësimet e projektit",
            Self::Spanish => "Revisa los datos del proyecto",
            Self::French => "Vérifiez les paramètres du projet",
            Self::Portuguese => "Verifique os dados do projeto",
            Self::Russian => "Проверьте параметры проекта",
            Self::Polish => "Sprawdź ustawienia projektu",
            Self::Ukrainian => "Перевірте параметри проєкту",
            Self::Turkish => "Proje ayarlarını denetleyin",
            Self::Greek => "Ελέγξτε τις ρυθμίσεις του έργου",
            Self::Hindi => "प्रोजेक्ट सेटिंग्स जाँचें",
            Self::Chinese => "检查项目设置",
            Self::Swedish => "Kontrollera projektinställningarna",
        }
    }

    pub fn operation_failed(self) -> &'static str {
        match self {
            Self::English => "Action failed. Check the details below.",
            Self::Italiano => "Operazione non riuscita. Consulta i dettagli e riprova.",
            Self::Shqip => "Veprimi dështoi. Kontrollo hollësitë dhe provo përsëri.",
            Self::Spanish => "La operación falló. Revisa los detalles y vuelve a intentarlo.",
            Self::French => "L'opération a échoué. Consultez les détails et réessayez.",
            Self::Portuguese => "A operação falhou. Reveja os detalhes e tente novamente.",
            Self::Russian => "Операция не удалась. Проверьте подробности и повторите попытку.",
            Self::Polish => "Operacja nie powiodła się. Sprawdź szczegóły i spróbuj ponownie.",
            Self::Ukrainian => "Операція не вдалася. Перегляньте подробиці та спробуйте ще раз.",
            Self::Turkish => "İşlem başarısız oldu. Ayrıntıları inceleyip yeniden deneyin.",
            Self::Greek => "Η λειτουργία απέτυχε. Ελέγξτε τις λεπτομέρειες και δοκιμάστε ξανά.",
            Self::Hindi => "कार्रवाई विफल रही। विवरण देखें और फिर से प्रयास करें।",
            Self::Chinese => "操作失败。请查看详情后重试。",
            Self::Swedish => "Åtgärden misslyckades. Granska detaljerna och försök igen.",
        }
    }
    pub fn ca_load_failed(self) -> &'static str {
        match self {
            Self::English => "Couldn't check the certificate. Refresh to try again.",
            Self::Italiano => "Stato del certificato non disponibile. Aggiorna per riprovare.",
            Self::Shqip => {
                "Statusi i certifikatës i padisponueshëm. Rifresko për të provuar përsëri."
            }
            Self::Spanish => "Estado del certificado no disponible. Actualiza para reintentar.",
            Self::French => "État du certificat indisponible. Actualisez pour réessayer.",
            Self::Portuguese => {
                "Estado do certificado indisponível. Atualize para tentar novamente."
            }
            Self::Russian => "Состояние сертификата недоступно. Обновите, чтобы повторить.",
            Self::Polish => "Stan certyfikatu niedostępny. Odśwież, aby spróbować ponownie.",
            Self::Ukrainian => "Стан сертифіката недоступний. Оновіть, щоб повторити.",
            Self::Turkish => "Sertifika durumu kullanılamıyor. Yenileyip tekrar deneyin.",
            Self::Greek => {
                "Η κατάσταση του πιστοποιητικού δεν είναι διαθέσιμη. Ανανεώστε για νέα προσπάθεια."
            }
            Self::Hindi => "प्रमाणपत्र स्थिति उपलब्ध नहीं। दोबारा प्रयास के लिए रीफ़्रेश करें।",
            Self::Chinese => "证书状态不可用。刷新以重试。",
            Self::Swedish => "Certifikatstatusen är otillgänglig. Uppdatera för att försöka igen.",
        }
    }
    pub fn projects_load_failed(self) -> &'static str {
        match self {
            Self::English => "Couldn't refresh projects. Showing the previous list.",
            Self::Italiano => {
                "Impossibile aggiornare i progetti. È mostrato l'ultimo elenco caricato."
            }
            Self::Shqip => "Lista nuk u rifreskua. Shfaqet lista e fundit e ngarkuar.",
            Self::Spanish => {
                "No se pudo actualizar la lista de proyectos. Se muestra la última lista cargada."
            }
            Self::French => {
                "La liste des projets n'a pas pu être actualisée. La dernière liste chargée est affichée."
            }
            Self::Portuguese => {
                "Não foi possível atualizar a lista de projetos. Mostra-se a última lista carregada."
            }
            Self::Russian => {
                "Не удалось обновить список проектов. Показан последний загруженный список."
            }
            Self::Polish => {
                "Nie udało się odświeżyć listy projektów. Wyświetlana jest ostatnia wczytana lista."
            }
            Self::Ukrainian => {
                "Не вдалося оновити список проєктів. Показано останній завантажений список."
            }
            Self::Turkish => "Proje listesi yenilenemedi. Son yüklenen liste gösteriliyor.",
            Self::Greek => {
                "Η λίστα έργων δεν ενημερώθηκε. Εμφανίζεται η τελευταία φορτωμένη λίστα."
            }
            Self::Hindi => "प्रोजेक्ट सूची रीफ़्रेश नहीं हो सकी। अंतिम लोड की गई सूची दिखाई जा रही है।",
            Self::Chinese => "无法刷新项目列表。正在显示上次加载的列表。",
            Self::Swedish => {
                "Projektlistan kunde inte uppdateras. Visar den senast laddade listan."
            }
        }
    }
    pub fn stop_hint(self) -> &'static str {
        match self {
            Self::English => {
                "Stops Local Web and all projects. Source files and databases are kept."
            }
            Self::Italiano => {
                "Ferma Local Web e tutti i progetti attivi. Sorgenti e dati dei database restano."
            }
            Self::Shqip => "Ndalon Local Web dhe projektet aktive. Skedarët dhe të dhënat ruhen.",
            Self::Spanish => {
                "Detiene Local Web y todos los proyectos activos. Los archivos de origen y los datos de las bases de datos se conservan."
            }
            Self::French => {
                "Arrête Local Web et tous les projets actifs. Les fichiers source et les données des bases sont conservés."
            }
            Self::Portuguese => {
                "Para o Local Web e todos os projetos ativos. Os ficheiros de origem e os dados das bases de dados são mantidos."
            }
            Self::Russian => {
                "Останавливает Local Web и все активные проекты. Исходные файлы и данные баз сохраняются."
            }
            Self::Polish => {
                "Zatrzymuje Local Web i wszystkie aktywne projekty. Pliki źródłowe i dane baz danych zostają zachowane."
            }
            Self::Ukrainian => {
                "Зупиняє Local Web і всі активні проєкти. Вихідні файли та дані баз зберігаються."
            }
            Self::Turkish => {
                "Local Web'i ve tüm etkin projeleri durdurur. Kaynak dosyalar ve veritabanı verileri korunur."
            }
            Self::Greek => {
                "Σταματά το Local Web και όλα τα ενεργά έργα. Τα αρχεία πηγαίου κώδικα και τα δεδομένα των βάσεων διατηρούνται."
            }
            Self::Hindi => {
                "Local Web और सभी सक्रिय प्रोजेक्ट बंद करता है। स्रोत फ़ाइलें और डेटाबेस डेटा सुरक्षित रहते हैं।"
            }
            Self::Chinese => "停止 Local Web 和所有活跃项目。源文件和数据库数据会保留。",
            Self::Swedish => {
                "Stoppar Local Web och alla aktiva projekt. Källfiler och databasdata behålls."
            }
        }
    }
    pub fn view_all_projects(self) -> &'static str {
        match self {
            Self::English => "View all projects",
            Self::Italiano => "Vedi tutti i progetti",
            Self::Shqip => "Shiko të gjitha projektet",
            Self::Spanish => "Ver todos los proyectos",
            Self::French => "Voir tous les projets",
            Self::Portuguese => "Ver todos os projetos",
            Self::Russian => "Показать все проекты",
            Self::Polish => "Zobacz wszystkie projekty",
            Self::Ukrainian => "Переглянути всі проєкти",
            Self::Turkish => "Tüm projeleri gör",
            Self::Greek => "Προβολή όλων των έργων",
            Self::Hindi => "सभी प्रोजेक्ट देखें",
            Self::Chinese => "查看所有项目",
            Self::Swedish => "Visa alla projekt",
        }
    }
    pub fn search_projects(self) -> &'static str {
        match self {
            Self::English => "Search projects",
            Self::Italiano => "Cerca progetti",
            Self::Shqip => "Kërko projekte",
            Self::Spanish => "Buscar proyectos",
            Self::French => "Rechercher des projets",
            Self::Portuguese => "Pesquisar projetos",
            Self::Russian => "Поиск проектов",
            Self::Polish => "Szukaj projektów",
            Self::Ukrainian => "Пошук проєктів",
            Self::Turkish => "Projelerde ara",
            Self::Greek => "Αναζήτηση έργων",
            Self::Hindi => "प्रोजेक्ट खोजें",
            Self::Chinese => "搜索项目",
            Self::Swedish => "Sök projekt",
        }
    }
    pub fn clear_search(self) -> &'static str {
        match self {
            Self::English => "Clear",
            Self::Italiano => "Azzera",
            Self::Shqip => "Pastro",
            Self::Spanish => "Borrar",
            Self::French => "Effacer",
            Self::Portuguese => "Limpar",
            Self::Russian => "Очистить",
            Self::Polish => "Wyczyść",
            Self::Ukrainian => "Очистити",
            Self::Turkish => "Temizle",
            Self::Greek => "Καθαρισμός",
            Self::Hindi => "साफ़ करें",
            Self::Chinese => "清除",
            Self::Swedish => "Rensa",
        }
    }
    pub fn no_search_results(self, query: &str) -> String {
        match self {
            Self::English => {
                format!("No matches for “{query}”. Clear the search to see all projects.")
            }
            Self::Italiano => format!(
                "Nessun progetto corrisponde a “{query}”. Azzera la ricerca per vedere tutti i progetti."
            ),
            Self::Shqip => format!(
                "Asnjë projekt për “{query}”. Pastro kërkimin për të parë të gjitha projektet."
            ),
            Self::Spanish => format!(
                "Ningún proyecto coincide con «{query}». Borra la búsqueda para ver todos los proyectos."
            ),
            Self::French => format!(
                "Aucun projet ne correspond à « {query} ». Effacez la recherche pour voir tous les projets."
            ),
            Self::Portuguese => format!(
                "Nenhum projeto corresponde a «{query}». Limpe a pesquisa para ver todos os projetos."
            ),
            Self::Russian => format!(
                "Нет проектов по запросу «{query}». Очистите поиск, чтобы увидеть все проекты."
            ),
            Self::Polish => format!(
                "Żaden projekt nie pasuje do „{query}”. Wyczyść wyszukiwanie, aby zobaczyć wszystkie projekty."
            ),
            Self::Ukrainian => format!(
                "Жоден проєкт не відповідає «{query}». Очистіть пошук, щоб побачити всі проєкти."
            ),
            Self::Turkish => format!(
                "“{query}” ile eşleşen proje yok. Tüm projeleri görmek için aramayı temizleyin."
            ),
            Self::Greek => format!(
                "Κανένα έργο δεν ταιριάζει με «{query}». Καθαρίστε την αναζήτηση για να δείτε όλα τα έργα."
            ),
            Self::Hindi => {
                format!("“{query}” से कोई प्रोजेक्ट मेल नहीं खाता। सभी प्रोजेक्ट देखने के लिए खोज साफ़ करें।")
            }
            Self::Chinese => {
                format!("没有匹配“{query}”的项目。清除搜索以查看所有项目。")
            }
            Self::Swedish => {
                format!("Inga projekt matchar ”{query}”. Rensa sökningen för att se alla projekt.")
            }
        }
    }
    pub fn database_management(self) -> &'static str {
        match self {
            Self::English => "Database management",
            Self::Italiano => "Gestione database",
            Self::Shqip => "Menaxhimi i bazës së dhënave",
            Self::Spanish => "Gestión de base de datos",
            Self::French => "Gestion de la base de données",
            Self::Portuguese => "Gestão da base de dados",
            Self::Russian => "Управление базой данных",
            Self::Polish => "Zarządzanie bazą danych",
            Self::Ukrainian => "Керування базою даних",
            Self::Turkish => "Veritabanı yönetimi",
            Self::Greek => "Διαχείριση βάσης δεδομένων",
            Self::Hindi => "डेटाबेस प्रबंधन",
            Self::Chinese => "数据库管理",
            Self::Swedish => "Databashantering",
        }
    }

    pub fn database_unavailable(self) -> &'static str {
        match self {
            Self::English => {
                "This project has no database. Add one in project settings to manage snapshots."
            }
            Self::Italiano => {
                "Questo progetto non ha un database. Aggiungine uno nelle impostazioni del progetto per gestire gli snapshot."
            }
            Self::Shqip => {
                "Ky projekt nuk ka bazë të dhënash. Shtoni një te cilësimet e projektit për të menaxhuar pamjet."
            }
            Self::Spanish => {
                "Este proyecto no tiene base de datos. Añade una en los ajustes del proyecto para gestionar instantáneas."
            }
            Self::French => {
                "Ce projet n'a pas de base de données. Ajoutez-en une dans les paramètres du projet pour gérer les instantanés."
            }
            Self::Portuguese => {
                "Este projeto não tem base de dados. Adicione uma nas definições do projeto para gerir instantâneos."
            }
            Self::Russian => {
                "У этого проекта нет базы данных. Добавьте её в настройках проекта, чтобы управлять снимками."
            }
            Self::Polish => {
                "Ten projekt nie ma bazy danych. Dodaj ją w ustawieniach projektu, aby zarządzać migawkami."
            }
            Self::Ukrainian => {
                "Цей проєкт не має бази даних. Додайте її в налаштуваннях проєкту, щоб керувати знімками."
            }
            Self::Turkish => {
                "Bu projede veritabanı yok. Anlık görüntüleri yönetmek için proje ayarlarından bir tane ekleyin."
            }
            Self::Greek => {
                "Αυτό το έργο δεν έχει βάση δεδομένων. Προσθέστε μία στις ρυθμίσεις του έργου για να διαχειρίζεστε στιγμιότυπα."
            }
            Self::Hindi => {
                "इस प्रोजेक्ट में डेटाबेस नहीं है। स्नैपशॉट प्रबंधित करने के लिए प्रोजेक्ट सेटिंग्स में एक जोड़ें।"
            }
            Self::Chinese => "此项目没有数据库。请在项目设置中添加数据库以管理快照。",
            Self::Swedish => {
                "Det här projektet har ingen databas. Lägg till en i projektinställningarna för att hantera ögonblicksbilder."
            }
        }
    }

    pub fn database_snapshots(self) -> &'static str {
        match self {
            Self::English => "Snapshots",
            Self::Italiano => "Snapshot",
            Self::Shqip => "Pamjet",
            Self::Spanish => "Instantáneas",
            Self::French => "Instantanés",
            Self::Portuguese => "Instantâneos",
            Self::Russian => "Снимки",
            Self::Polish => "Migawki",
            Self::Ukrainian => "Знімки",
            Self::Turkish => "Anlık görüntüler",
            Self::Greek => "Στιγμιότυπα",
            Self::Hindi => "स्नैपशॉट",
            Self::Chinese => "快照",
            Self::Swedish => "Ögonblicksbilder",
        }
    }

    pub fn database_snapshot_name(self) -> &'static str {
        match self {
            Self::English => "Snapshot name (optional)",
            Self::Italiano => "Nome snapshot (facoltativo)",
            Self::Shqip => "Emri i pamjes (opsional)",
            Self::Spanish => "Nombre de la instantánea (opcional)",
            Self::French => "Nom de l'instantané (facultatif)",
            Self::Portuguese => "Nome do instantâneo (opcional)",
            Self::Russian => "Имя снимка (необязательно)",
            Self::Polish => "Nazwa migawki (opcjonalnie)",
            Self::Ukrainian => "Назва знімка (необов’язково)",
            Self::Turkish => "Anlık görüntü adı (isteğe bağlı)",
            Self::Greek => "Όνομα στιγμιότυπου (προαιρετικό)",
            Self::Hindi => "स्नैपशॉट नाम (वैकल्पिक)",
            Self::Chinese => "快照名称（可选）",
            Self::Swedish => "Namn på ögonblicksbild (valfritt)",
        }
    }

    pub fn database_create_snapshot(self) -> &'static str {
        match self {
            Self::English => "Create snapshot",
            Self::Italiano => "Crea snapshot",
            Self::Shqip => "Krijo pamje",
            Self::Spanish => "Crear instantánea",
            Self::French => "Créer un instantané",
            Self::Portuguese => "Criar instantâneo",
            Self::Russian => "Создать снимок",
            Self::Polish => "Utwórz migawkę",
            Self::Ukrainian => "Створити знімок",
            Self::Turkish => "Anlık görüntü oluştur",
            Self::Greek => "Δημιουργία στιγμιότυπου",
            Self::Hindi => "स्नैपशॉट बनाएँ",
            Self::Chinese => "创建快照",
            Self::Swedish => "Skapa ögonblicksbild",
        }
    }

    pub fn database_refresh(self) -> &'static str {
        match self {
            Self::English => "Refresh list",
            Self::Italiano => "Aggiorna elenco",
            Self::Shqip => "Rifresko listën",
            Self::Spanish => "Actualizar lista",
            Self::French => "Actualiser la liste",
            Self::Portuguese => "Atualizar lista",
            Self::Russian => "Обновить список",
            Self::Polish => "Odśwież listę",
            Self::Ukrainian => "Оновити список",
            Self::Turkish => "Listeyi yenile",
            Self::Greek => "Ανανέωση λίστας",
            Self::Hindi => "सूची ताज़ा करें",
            Self::Chinese => "刷新列表",
            Self::Swedish => "Uppdatera listan",
        }
    }

    pub fn database_empty(self) -> &'static str {
        match self {
            Self::English => "No snapshots yet.",
            Self::Italiano => "Nessuno snapshot.",
            Self::Shqip => "Nuk ka pamje ende.",
            Self::Spanish => "Aún no hay instantáneas.",
            Self::French => "Aucun instantané pour le moment.",
            Self::Portuguese => "Ainda não há instantâneos.",
            Self::Russian => "Снимков пока нет.",
            Self::Polish => "Brak migawek.",
            Self::Ukrainian => "Знімків ще немає.",
            Self::Turkish => "Henüz anlık görüntü yok.",
            Self::Greek => "Δεν υπάρχουν στιγμιότυπα ακόμη.",
            Self::Hindi => "अभी कोई स्नैपशॉट नहीं है।",
            Self::Chinese => "暂无快照。",
            Self::Swedish => "Inga ögonblicksbilder ännu.",
        }
    }

    pub fn database_snapshot_column(self) -> &'static str {
        match self {
            Self::English | Self::Italiano => "Snapshot",
            Self::Shqip => "Pamja",
            Self::Spanish => "Instantánea",
            Self::French => "Instantané",
            Self::Portuguese => "Instantâneo",
            Self::Russian => "Снимок",
            Self::Polish => "Migawka",
            Self::Ukrainian => "Знімок",
            Self::Turkish => "Anlık görüntü",
            Self::Greek => "Στιγμιότυπο",
            Self::Hindi => "स्नैपशॉट",
            Self::Chinese => "快照",
            Self::Swedish => "Ögonblicksbild",
        }
    }

    pub fn database_created_column(self) -> &'static str {
        match self {
            Self::English => "Created (UTC)",
            Self::Italiano => "Creato (UTC)",
            Self::Shqip => "Krijuar (UTC)",
            Self::Spanish => "Creada (UTC)",
            Self::French => "Créé (UTC)",
            Self::Portuguese => "Criado (UTC)",
            Self::Russian => "Создан (UTC)",
            Self::Polish => "Utworzono (UTC)",
            Self::Ukrainian => "Створено (UTC)",
            Self::Turkish => "Oluşturuldu (UTC)",
            Self::Greek => "Δημιουργήθηκε (UTC)",
            Self::Hindi => "बनाया गया (UTC)",
            Self::Chinese => "创建时间 (UTC)",
            Self::Swedish => "Skapad (UTC)",
        }
    }

    pub fn database_size_column(self) -> &'static str {
        match self {
            Self::English => "Size",
            Self::Italiano => "Dimensione",
            Self::Shqip => "Madhësia",
            Self::Spanish => "Tamaño",
            Self::French => "Taille",
            Self::Portuguese => "Tamanho",
            Self::Russian => "Размер",
            Self::Polish => "Rozmiar",
            Self::Ukrainian => "Розмір",
            Self::Turkish => "Boyut",
            Self::Greek => "Μέγεθος",
            Self::Hindi => "आकार",
            Self::Chinese => "大小",
            Self::Swedish => "Storlek",
        }
    }

    pub fn database_actions_column(self) -> &'static str {
        match self {
            Self::English | Self::French => "Actions",
            Self::Italiano => "Azioni",
            Self::Shqip => "Veprimet",
            Self::Spanish => "Acciones",
            Self::Portuguese => "Ações",
            Self::Russian => "Действия",
            Self::Polish => "Akcje",
            Self::Ukrainian => "Дії",
            Self::Turkish => "İşlemler",
            Self::Greek => "Ενέργειες",
            Self::Hindi => "क्रियाएँ",
            Self::Chinese => "操作",
            Self::Swedish => "Åtgärder",
        }
    }

    pub fn database_safety_tag(self) -> &'static str {
        match self {
            Self::English => "safety",
            Self::Italiano => "sicurezza",
            Self::Shqip => "siguria",
            Self::Spanish => "seguridad",
            Self::French => "sécurité",
            Self::Portuguese => "segurança",
            Self::Russian => "безопасность",
            Self::Polish => "bezpieczeństwo",
            Self::Ukrainian => "безпека",
            Self::Turkish => "güvenlik",
            Self::Greek => "ασφάλεια",
            Self::Hindi => "सुरक्षा",
            Self::Chinese => "安全",
            Self::Swedish => "säkerhet",
        }
    }

    pub fn database_restore(self) -> &'static str {
        match self {
            Self::English => "Restore",
            Self::Italiano => "Ripristina",
            Self::Shqip => "Rikthe",
            Self::Spanish | Self::Portuguese => "Restaurar",
            Self::French => "Restaurer",
            Self::Russian => "Восстановить",
            Self::Polish => "Przywróć",
            Self::Ukrainian => "Відновити",
            Self::Turkish => "Geri yükle",
            Self::Greek => "Επαναφορά",
            Self::Hindi => "पुनर्स्थापित करें",
            Self::Chinese => "恢复",
            Self::Swedish => "Återställ",
        }
    }

    pub fn database_export(self) -> &'static str {
        match self {
            Self::English => "Export SQL",
            Self::Italiano => "Esporta SQL",
            Self::Shqip => "Eksporto SQL",
            Self::Spanish | Self::Portuguese => "Exportar SQL",
            Self::French => "Exporter SQL",
            Self::Russian => "Экспорт SQL",
            Self::Polish => "Eksportuj SQL",
            Self::Ukrainian => "Експорт SQL",
            Self::Turkish => "SQL dışa aktar",
            Self::Greek => "Εξαγωγή SQL",
            Self::Hindi => "SQL निर्यात करें",
            Self::Chinese => "导出 SQL",
            Self::Swedish => "Exportera SQL",
        }
    }

    pub fn database_import(self) -> &'static str {
        match self {
            Self::English => "Import SQL",
            Self::Italiano => "Importa SQL",
            Self::Shqip => "Importo SQL",
            Self::Spanish | Self::Portuguese => "Importar SQL",
            Self::French => "Importer SQL",
            Self::Russian => "Импорт SQL",
            Self::Polish => "Importuj SQL",
            Self::Ukrainian => "Імпорт SQL",
            Self::Turkish => "SQL içe aktar",
            Self::Greek => "Εισαγωγή SQL",
            Self::Hindi => "SQL आयात करें",
            Self::Chinese => "导入 SQL",
            Self::Swedish => "Importera SQL",
        }
    }

    pub fn database_cleanup(self) -> &'static str {
        match self {
            Self::English => "Delete all",
            Self::Italiano => "Elimina tutto",
            Self::Shqip => "Fshi të gjitha",
            Self::Spanish => "Eliminar todo",
            Self::French => "Tout supprimer",
            Self::Portuguese => "Eliminar tudo",
            Self::Russian => "Удалить все",
            Self::Polish => "Usuń wszystko",
            Self::Ukrainian => "Видалити все",
            Self::Turkish => "Tümünü sil",
            Self::Greek => "Διαγραφή όλων",
            Self::Hindi => "सभी हटाएँ",
            Self::Chinese => "全部删除",
            Self::Swedish => "Ta bort alla",
        }
    }

    pub fn database_loading(self) -> &'static str {
        match self {
            Self::English => "Loading snapshots…",
            Self::Italiano => "Caricamento snapshot…",
            Self::Shqip => "Po ngarkohen pamjet…",
            Self::Spanish => "Cargando instantáneas…",
            Self::French => "Chargement des instantanés…",
            Self::Portuguese => "A carregar instantâneos…",
            Self::Russian => "Загрузка снимков…",
            Self::Polish => "Ładowanie migawek…",
            Self::Ukrainian => "Завантаження знімків…",
            Self::Turkish => "Anlık görüntüler yükleniyor…",
            Self::Greek => "Φόρτωση στιγμιότυπων…",
            Self::Hindi => "स्नैपशॉट लोड हो रहे हैं…",
            Self::Chinese => "正在加载快照…",
            Self::Swedish => "Läser in ögonblicksbilder…",
        }
    }

    pub fn database_load_failed(self) -> &'static str {
        match self {
            Self::English => "Couldn't load snapshots.",
            Self::Italiano => "Impossibile caricare gli snapshot.",
            Self::Shqip => "Pamjet nuk u ngarkuan.",
            Self::Spanish => "No se pudieron cargar las instantáneas.",
            Self::French => "Impossible de charger les instantanés.",
            Self::Portuguese => "Não foi possível carregar os instantâneos.",
            Self::Russian => "Не удалось загрузить снимки.",
            Self::Polish => "Nie udało się wczytać migawek.",
            Self::Ukrainian => "Не вдалося завантажити знімки.",
            Self::Turkish => "Anlık görüntüler yüklenemedi.",
            Self::Greek => "Δεν ήταν δυνατή η φόρτωση των στιγμιότυπων.",
            Self::Hindi => "स्नैपशॉट लोड नहीं हो सके।",
            Self::Chinese => "无法加载快照。",
            Self::Swedish => "Det gick inte att läsa in ögonblicksbilder.",
        }
    }

    pub fn database_busy(self) -> &'static str {
        match self {
            Self::English => "A database operation is running…",
            Self::Italiano => "Operazione sul database in corso…",
            Self::Shqip => "Një veprim në bazën e të dhënave po kryhet…",
            Self::Spanish => "Hay una operación de base de datos en curso…",
            Self::French => "Une opération de base de données est en cours…",
            Self::Portuguese => "Está em curso uma operação de base de dados…",
            Self::Russian => "Выполняется операция с базой данных…",
            Self::Polish => "Trwa operacja na bazie danych…",
            Self::Ukrainian => "Виконується операція з базою даних…",
            Self::Turkish => "Veritabanı işlemi sürüyor…",
            Self::Greek => "Εκτελείται λειτουργία βάσης δεδομένων…",
            Self::Hindi => "डेटाबेस कार्रवाई चल रही है…",
            Self::Chinese => "数据库操作正在进行…",
            Self::Swedish => "En databasåtgärd pågår…",
        }
    }

    pub fn database_export_title(self) -> &'static str {
        match self {
            Self::English => "Export database",
            Self::Italiano => "Esporta database",
            Self::Shqip => "Eksporto bazën e të dhënave",
            Self::Spanish => "Exportar base de datos",
            Self::French => "Exporter la base de données",
            Self::Portuguese => "Exportar base de dados",
            Self::Russian => "Экспорт базы данных",
            Self::Polish => "Eksportuj bazę danych",
            Self::Ukrainian => "Експорт бази даних",
            Self::Turkish => "Veritabanını dışa aktar",
            Self::Greek => "Εξαγωγή βάσης δεδομένων",
            Self::Hindi => "डेटाबेस निर्यात करें",
            Self::Chinese => "导出数据库",
            Self::Swedish => "Exportera databas",
        }
    }

    pub fn database_export_body(self) -> &'static str {
        match self {
            Self::English => {
                "Write a SQL dump. The extension chooses compression: .sql, .sql.gz, or .sql.zst."
            }
            Self::Italiano => {
                "Scrivi un dump SQL. L'estensione sceglie la compressione: .sql, .sql.gz o .sql.zst."
            }
            Self::Shqip => {
                "Shkruaj një dump SQL. Zgjatja zgjedh kompresimin: .sql, .sql.gz ose .sql.zst."
            }
            Self::Spanish => {
                "Escribe un volcado SQL. La extensión elige la compresión: .sql, .sql.gz o .sql.zst."
            }
            Self::French => {
                "Écrivez un dump SQL. L'extension choisit la compression : .sql, .sql.gz ou .sql.zst."
            }
            Self::Portuguese => {
                "Escreva um dump SQL. A extensão escolhe a compressão: .sql, .sql.gz ou .sql.zst."
            }
            Self::Russian => {
                "Создайте SQL-дамп. Расширение определяет сжатие: .sql, .sql.gz или .sql.zst."
            }
            Self::Polish => {
                "Zapisz zrzut SQL. Rozszerzenie wybiera kompresję: .sql, .sql.gz lub .sql.zst."
            }
            Self::Ukrainian => {
                "Створіть SQL-дамп. Розширення визначає стиснення: .sql, .sql.gz або .sql.zst."
            }
            Self::Turkish => {
                "SQL dökümü yazın. Uzantı sıkıştırmayı seçer: .sql, .sql.gz veya .sql.zst."
            }
            Self::Greek => {
                "Γράψτε ένα SQL dump. Η επέκταση επιλέγει τη συμπίεση: .sql, .sql.gz ή .sql.zst."
            }
            Self::Hindi => "SQL डंप लिखें। एक्सटेंशन संपीड़न चुनता है: .sql, .sql.gz या .sql.zst.",
            Self::Chinese => "写入 SQL 转储。扩展名决定压缩方式：.sql、.sql.gz 或 .sql.zst。",
            Self::Swedish => {
                "Skriv en SQL-dump. Filändelsen väljer komprimering: .sql, .sql.gz eller .sql.zst."
            }
        }
    }

    pub fn database_path(self) -> &'static str {
        match self {
            Self::English => "File path",
            Self::Italiano => "Percorso file",
            Self::Shqip => "Rruga e skedarit",
            Self::Spanish => "Ruta del archivo",
            Self::French => "Chemin du fichier",
            Self::Portuguese => "Caminho do ficheiro",
            Self::Russian => "Путь к файлу",
            Self::Polish => "Ścieżka pliku",
            Self::Ukrainian => "Шлях до файлу",
            Self::Turkish => "Dosya yolu",
            Self::Greek => "Διαδρομή αρχείου",
            Self::Hindi => "फ़ाइल पथ",
            Self::Chinese => "文件路径",
            Self::Swedish => "Filsökväg",
        }
    }

    pub fn database_absolute_path(self) -> &'static str {
        match self {
            Self::English => "Use an absolute file path.",
            Self::Italiano => "Usa un percorso file assoluto.",
            Self::Shqip => "Përdorni një rrugë absolute skedari.",
            Self::Spanish => "Usa una ruta de archivo absoluta.",
            Self::French => "Utilisez un chemin de fichier absolu.",
            Self::Portuguese => "Use um caminho de ficheiro absoluto.",
            Self::Russian => "Используйте абсолютный путь к файлу.",
            Self::Polish => "Użyj bezwzględnej ścieżki pliku.",
            Self::Ukrainian => "Використовуйте абсолютний шлях до файлу.",
            Self::Turkish => "Mutlak bir dosya yolu kullanın.",
            Self::Greek => "Χρησιμοποιήστε απόλυτη διαδρομή αρχείου.",
            Self::Hindi => "पूर्ण फ़ाइल पथ का उपयोग करें।",
            Self::Chinese => "使用绝对文件路径。",
            Self::Swedish => "Använd en absolut filsökväg.",
        }
    }

    pub fn database_replace_existing(self) -> &'static str {
        match self {
            Self::English => "Replace an existing file",
            Self::Italiano => "Sostituisci un file esistente",
            Self::Shqip => "Zëvendëso një skedar ekzistues",
            Self::Spanish => "Reemplazar un archivo existente",
            Self::French => "Remplacer un fichier existant",
            Self::Portuguese => "Substituir um ficheiro existente",
            Self::Russian => "Заменить существующий файл",
            Self::Polish => "Zastąp istniejący plik",
            Self::Ukrainian => "Замінити наявний файл",
            Self::Turkish => "Mevcut dosyayı değiştir",
            Self::Greek => "Αντικατάσταση υπάρχοντος αρχείου",
            Self::Hindi => "मौजूदा फ़ाइल बदलें",
            Self::Chinese => "替换现有文件",
            Self::Swedish => "Ersätt en befintlig fil",
        }
    }

    pub fn database_import_title(self) -> &'static str {
        match self {
            Self::English => "Import SQL",
            Self::Italiano => "Importa SQL",
            Self::Shqip => "Importo SQL",
            Self::Spanish | Self::Portuguese => "Importar SQL",
            Self::French => "Importer SQL",
            Self::Russian => "Импорт SQL",
            Self::Polish => "Importuj SQL",
            Self::Ukrainian => "Імпорт SQL",
            Self::Turkish => "SQL içe aktar",
            Self::Greek => "Εισαγωγή SQL",
            Self::Hindi => "SQL आयात करें",
            Self::Chinese => "导入 SQL",
            Self::Swedish => "Importera SQL",
        }
    }

    pub fn database_import_body(self) -> &'static str {
        match self {
            Self::English => {
                "The dump is checked before anything changes. Existing objects are replaced unless you keep them."
            }
            Self::Italiano => {
                "Il dump viene controllato prima di modificare qualcosa. Gli oggetti esistenti vengono sostituiti se non li mantieni."
            }
            Self::Shqip => {
                "Dump-i kontrollohet përpara se të ndryshojë diçka. Objektet ekzistuese zëvendësohen nëse nuk i mbani."
            }
            Self::Spanish => {
                "El volcado se comprueba antes de cambiar nada. Los objetos existentes se reemplazan salvo que los conserves."
            }
            Self::French => {
                "Le dump est vérifié avant toute modification. Les objets existants sont remplacés sauf si vous les conservez."
            }
            Self::Portuguese => {
                "O dump é verificado antes de alterar algo. Os objetos existentes são substituídos, salvo se os mantiver."
            }
            Self::Russian => {
                "Дамп проверяется до любых изменений. Существующие объекты заменяются, если их не сохранить."
            }
            Self::Polish => {
                "Zrzut jest sprawdzany przed zmianami. Istniejące obiekty są zastępowane, chyba że je zachowasz."
            }
            Self::Ukrainian => {
                "Дамп перевіряється до будь-яких змін. Наявні об’єкти замінюються, якщо їх не зберегти."
            }
            Self::Turkish => {
                "Döküm, herhangi bir değişiklikten önce denetlenir. Mevcut nesneler, onları korumadığınız sürece değiştirilir."
            }
            Self::Greek => {
                "Το dump ελέγχεται πριν αλλάξει οτιδήποτε. Τα υπάρχοντα αντικείμενα αντικαθίστανται εκτός αν τα διατηρήσετε."
            }
            Self::Hindi => {
                "कुछ भी बदलने से पहले डंप की जाँच होती है। मौजूदा ऑब्जेक्ट तब तक बदले जाते हैं जब तक आप उन्हें न रखें।"
            }
            Self::Chinese => "更改任何内容前会先检查转储。除非保留现有对象，否则它们会被替换。",
            Self::Swedish => {
                "Dumphin kontrolleras innan något ändras. Befintliga objekt ersätts om du inte behåller dem."
            }
        }
    }

    pub fn database_keep_existing(self) -> &'static str {
        match self {
            Self::English => "Keep existing objects (no drop)",
            Self::Italiano => "Mantieni gli oggetti esistenti (senza drop)",
            Self::Shqip => "Mbaj objektet ekzistuese (pa drop)",
            Self::Spanish => "Conservar objetos existentes (sin drop)",
            Self::French => "Conserver les objets existants (sans drop)",
            Self::Portuguese => "Manter objetos existentes (sem drop)",
            Self::Russian => "Сохранить существующие объекты (без drop)",
            Self::Polish => "Zachowaj istniejące obiekty (bez drop)",
            Self::Ukrainian => "Зберегти наявні об’єкти (без drop)",
            Self::Turkish => "Mevcut nesneleri koru (drop yok)",
            Self::Greek => "Διατήρηση υπαρχόντων αντικειμένων (χωρίς drop)",
            Self::Hindi => "मौजूदा ऑब्जेक्ट रखें (drop नहीं)",
            Self::Chinese => "保留现有对象（不删除）",
            Self::Swedish => "Behåll befintliga objekt (ingen drop)",
        }
    }

    pub fn database_no_safety(self) -> &'static str {
        match self {
            Self::English => "No safety snapshot will be created. Recovery will not be possible.",
            Self::Italiano => {
                "Nessuno snapshot di sicurezza verrà creato. Il ripristino non sarà possibile."
            }
            Self::Shqip => {
                "Nuk do të krijohet asnjë pamje sigurie. Rikthimi nuk do të jetë i mundur."
            }
            Self::Spanish => {
                "No se creará ninguna instantánea de seguridad. No será posible recuperar."
            }
            Self::French => {
                "Aucun instantané de sécurité ne sera créé. La récupération sera impossible."
            }
            Self::Portuguese => {
                "Não será criado nenhum instantâneo de segurança. A recuperação não será possível."
            }
            Self::Russian => {
                "Снимок безопасности не будет создан. Восстановление будет невозможно."
            }
            Self::Polish => {
                "Migawka bezpieczeństwa nie zostanie utworzona. Odzyskanie nie będzie możliwe."
            }
            Self::Ukrainian => "Знімок безпеки не буде створено. Відновлення буде неможливим.",
            Self::Turkish => {
                "Güvenlik anlık görüntüsü oluşturulmayacak. Kurtarma mümkün olmayacak."
            }
            Self::Greek => {
                "Δεν θα δημιουργηθεί στιγμιότυπο ασφαλείας. Η ανάκτηση δεν θα είναι δυνατή."
            }
            Self::Hindi => "कोई सुरक्षा स्नैपशॉट नहीं बनाया जाएगा। पुनर्प्राप्ति संभव नहीं होगी।",
            Self::Chinese => "不会创建安全快照。将无法恢复。",
            Self::Swedish => {
                "Ingen säkerhetsögonblicksbild skapas. Återställning blir inte möjlig."
            }
        }
    }

    pub fn database_safety_first(self) -> &'static str {
        match self {
            Self::English => "Create a safety snapshot first",
            Self::Italiano => "Crea prima uno snapshot di sicurezza",
            Self::Shqip => "Krijo fillimisht një pamje sigurie",
            Self::Spanish => "Crear primero una instantánea de seguridad",
            Self::French => "Créer d'abord un instantané de sécurité",
            Self::Portuguese => "Criar primeiro um instantâneo de segurança",
            Self::Russian => "Сначала создать снимок безопасности",
            Self::Polish => "Najpierw utwórz migawkę bezpieczeństwa",
            Self::Ukrainian => "Спочатку створити знімок безпеки",
            Self::Turkish => "Önce bir güvenlik anlık görüntüsü oluştur",
            Self::Greek => "Δημιουργία στιγμιότυπου ασφαλείας πρώτα",
            Self::Hindi => "पहले सुरक्षा स्नैपशॉट बनाएँ",
            Self::Chinese => "先创建安全快照",
            Self::Swedish => "Skapa en säkerhetsögonblicksbild först",
        }
    }

    pub fn database_restore_title(self) -> &'static str {
        match self {
            Self::English => "Restore snapshot",
            Self::Italiano => "Ripristina snapshot",
            Self::Shqip => "Rikthe pamjen",
            Self::Spanish => "Restaurar instantánea",
            Self::French => "Restaurer l'instantané",
            Self::Portuguese => "Restaurar instantâneo",
            Self::Russian => "Восстановить снимок",
            Self::Polish => "Przywróć migawkę",
            Self::Ukrainian => "Відновити знімок",
            Self::Turkish => "Anlık görüntüyü geri yükle",
            Self::Greek => "Επαναφορά στιγμιότυπου",
            Self::Hindi => "स्नैपशॉट पुनर्स्थापित करें",
            Self::Chinese => "恢复快照",
            Self::Swedish => "Återställ ögonblicksbild",
        }
    }

    pub fn database_restore_body(self, name: &str, project: &str) -> String {
        match self {
            Self::English => {
                format!("Restoring {name} replaces all current database data in {project}.")
            }
            Self::Italiano => format!(
                "Il ripristino di {name} sostituisce tutti i dati attuali del database in {project}."
            ),
            Self::Shqip => format!(
                "Rikthimi i {name} zëvendëson të gjitha të dhënat aktuale të bazës në {project}."
            ),
            Self::Spanish => format!(
                "Restaurar {name} reemplaza todos los datos actuales de la base de datos en {project}."
            ),
            Self::French => format!(
                "La restauration de {name} remplace toutes les données actuelles de la base de {project}."
            ),
            Self::Portuguese => format!(
                "Restaurar {name} substitui todos os dados atuais da base de dados em {project}."
            ),
            Self::Russian => {
                format!("Восстановление {name} заменит все текущие данные базы в {project}.")
            }
            Self::Polish => {
                format!("Przywrócenie {name} zastąpi wszystkie bieżące dane bazy w {project}.")
            }
            Self::Ukrainian => {
                format!("Відновлення {name} замінить усі поточні дані бази в {project}.")
            }
            Self::Turkish => format!(
                "{name} geri yüklenmesi {project} içindeki tüm güncel veritabanı verilerini değiştirir."
            ),
            Self::Greek => format!(
                "Η επαναφορά του {name} αντικαθιστά όλα τα τρέχοντα δεδομένα της βάσης στο {project}."
            ),
            Self::Hindi => {
                format!("{name} को पुनर्स्थापित करने से {project} के सभी मौजूदा डेटाबेस डेटा बदल जाते हैं।")
            }
            Self::Chinese => format!("恢复 {name} 将替换 {project} 中的所有当前数据库数据。"),
            Self::Swedish => {
                format!("Återställning av {name} ersätter alla aktuella databasdata i {project}.")
            }
        }
    }

    pub fn database_delete_title(self) -> &'static str {
        match self {
            Self::English => "Delete snapshot",
            Self::Italiano => "Elimina snapshot",
            Self::Shqip => "Fshi pamjen",
            Self::Spanish => "Eliminar instantánea",
            Self::French => "Supprimer l'instantané",
            Self::Portuguese => "Eliminar instantâneo",
            Self::Russian => "Удалить снимок",
            Self::Polish => "Usuń migawkę",
            Self::Ukrainian => "Видалити знімок",
            Self::Turkish => "Anlık görüntüyü sil",
            Self::Greek => "Διαγραφή στιγμιότυπου",
            Self::Hindi => "स्नैपशॉट हटाएँ",
            Self::Chinese => "删除快照",
            Self::Swedish => "Ta bort ögonblicksbild",
        }
    }

    pub fn database_delete_body(self, name: &str, project: &str) -> String {
        match self {
            Self::English => format!("Deleting {name} from {project} is irreversible."),
            Self::Italiano => {
                format!("L'eliminazione di {name} da {project} è irreversibile.")
            }
            Self::Shqip => format!("Fshirja e {name} nga {project} është e pakthyeshme."),
            Self::Spanish => format!("Eliminar {name} de {project} es irreversible."),
            Self::French => format!("Supprimer {name} de {project} est irréversible."),
            Self::Portuguese => format!("Eliminar {name} de {project} é irreversível."),
            Self::Russian => format!("Удаление {name} из {project} необратимо."),
            Self::Polish => format!("Usunięcie {name} z {project} jest nieodwracalne."),
            Self::Ukrainian => format!("Видалення {name} з {project} є незворотним."),
            Self::Turkish => format!("{name} öğesini {project} içinden silmek geri alınamaz."),
            Self::Greek => format!("Η διαγραφή του {name} από το {project} είναι μη αναστρέψιμη."),
            Self::Hindi => format!("{project} से {name} हटाना अपरिवर्तनीय है।"),
            Self::Chinese => format!("从 {project} 删除 {name} 不可撤销。"),
            Self::Swedish => format!("Borttagning av {name} från {project} är oåterkallelig."),
        }
    }

    pub fn database_cleanup_title(self) -> &'static str {
        match self {
            Self::English => "Delete all snapshots",
            Self::Italiano => "Elimina tutti gli snapshot",
            Self::Shqip => "Fshi të gjitha pamjet",
            Self::Spanish => "Eliminar todas las instantáneas",
            Self::French => "Supprimer tous les instantanés",
            Self::Portuguese => "Eliminar todos os instantâneos",
            Self::Russian => "Удалить все снимки",
            Self::Polish => "Usuń wszystkie migawki",
            Self::Ukrainian => "Видалити всі знімки",
            Self::Turkish => "Tüm anlık görüntüleri sil",
            Self::Greek => "Διαγραφή όλων των στιγμιότυπων",
            Self::Hindi => "सभी स्नैपशॉट हटाएँ",
            Self::Chinese => "删除所有快照",
            Self::Swedish => "Ta bort alla ögonblicksbilder",
        }
    }

    pub fn database_cleanup_body(self, project: &str) -> String {
        match self {
            Self::English => format!("Every snapshot of {project} is deleted permanently."),
            Self::Italiano => {
                format!("Ogni snapshot di {project} viene eliminato definitivamente.")
            }
            Self::Shqip => format!("Të gjitha pamjet e {project} fshihen përgjithmonë."),
            Self::Spanish => {
                format!("Todas las instantáneas de {project} se eliminan permanentemente.")
            }
            Self::French => {
                format!("Tous les instantanés de {project} sont supprimés définitivement.")
            }
            Self::Portuguese => {
                format!("Todos os instantâneos de {project} são eliminados permanentemente.")
            }
            Self::Russian => {
                format!("Все снимки {project} будут удалены безвозвратно.")
            }
            Self::Polish => {
                format!("Wszystkie migawki {project} zostaną trwale usunięte.")
            }
            Self::Ukrainian => {
                format!("Усі знімки {project} буде видалено назавжди.")
            }
            Self::Turkish => {
                format!("{project} için tüm anlık görüntüler kalıcı olarak silinir.")
            }
            Self::Greek => {
                format!("Όλα τα στιγμιότυπα του {project} διαγράφονται οριστικά.")
            }
            Self::Hindi => format!("{project} के सभी स्नैपशॉट स्थायी रूप से हटा दिए जाते हैं।"),
            Self::Chinese => format!("{project} 的所有快照将被永久删除。"),
            Self::Swedish => {
                format!("Alla ögonblicksbilder för {project} tas bort permanent.")
            }
        }
    }

    pub fn project_details(self) -> &'static str {
        match self {
            Self::English => "Details",
            Self::Italiano => "Dettagli",
            Self::Shqip => "Hollësi",
            Self::Spanish => "Detalles",
            Self::French => "Détails",
            Self::Portuguese => "Detalhes",
            Self::Russian => "Подробности",
            Self::Polish => "Szczegóły",
            Self::Ukrainian => "Подробиці",
            Self::Turkish => "Ayrıntılar",
            Self::Greek => "Λεπτομέρειες",
            Self::Hindi => "विवरण",
            Self::Chinese => "详情",
            Self::Swedish => "Detaljer",
        }
    }
    pub fn reveal_environment(self) -> &'static str {
        match self {
            Self::English => "Show connection settings",
            Self::Italiano => "Mostra dati di connessione",
            Self::Shqip => "Shfaq cilësimet e lidhjes",
            Self::Spanish => "Mostrar datos de conexión",
            Self::French => "Afficher les paramètres de connexion",
            Self::Portuguese => "Mostrar dados de ligação",
            Self::Russian => "Показать параметры подключения",
            Self::Polish => "Pokaż ustawienia połączenia",
            Self::Ukrainian => "Показати параметри підключення",
            Self::Turkish => "Bağlantı ayarlarını göster",
            Self::Greek => "Εμφάνιση ρυθμίσεων σύνδεσης",
            Self::Hindi => "कनेक्शन सेटिंग्स दिखाएँ",
            Self::Chinese => "显示连接设置",
            Self::Swedish => "Visa anslutningsinställningar",
        }
    }
    pub fn environment_help(self) -> &'static str {
        match self {
            Self::English => {
                "Use these values in your app's config. Local Web won't edit your files."
            }
            Self::Italiano => {
                "Usa questi valori nella configurazione dell'app. Local Web non modifica il file .env."
            }
            Self::Shqip => {
                "Përdor këto vlera në konfigurimin e aplikacionit. Local Web nuk ndryshon skedarin .env."
            }
            Self::Spanish => {
                "Usa estos valores en la configuración de tu app. Local Web no modifica tu archivo .env."
            }
            Self::French => {
                "Utilisez ces valeurs dans la configuration de votre app. Local Web ne modifie pas votre fichier .env."
            }
            Self::Portuguese => {
                "Use estes valores na configuração da sua app. O Local Web não altera o seu ficheiro .env."
            }
            Self::Russian => {
                "Используйте эти значения в конфигурации приложения. Local Web не изменяет ваш файл .env."
            }
            Self::Polish => {
                "Użyj tych wartości w konfiguracji aplikacji. Local Web nie modyfikuje pliku .env."
            }
            Self::Ukrainian => {
                "Використовуйте ці значення в конфігурації застосунку. Local Web не змінює ваш файл .env."
            }
            Self::Turkish => {
                "Bu değerleri uygulamanızın yapılandırmasında kullanın. Local Web .env dosyanızı değiştirmez."
            }
            Self::Greek => {
                "Χρησιμοποιήστε αυτές τις τιμές στη ρύθμιση της εφαρμογής σας. Το Local Web δεν τροποποιεί το αρχείο .env."
            }
            Self::Hindi => {
                "इन मानों को अपने ऐप की कॉन्फ़िगरेशन में उपयोग करें। Local Web आपकी .env फ़ाइल नहीं बदलता।"
            }
            Self::Chinese => "在应用配置中使用这些值。Local Web 不会修改你的 .env 文件。",
            Self::Swedish => {
                "Använd dessa värden i appens konfiguration. Local Web redigerar inte din .env-fil."
            }
        }
    }
    pub fn copy_environment(self) -> &'static str {
        match self {
            Self::English => "Copy as .env",
            Self::Italiano => "Copia come .env",
            Self::Shqip => "Kopjo si .env",
            Self::Spanish | Self::Portuguese => "Copiar como .env",
            Self::French => "Copier en .env",
            Self::Russian => "Скопировать как .env",
            Self::Polish => "Kopiuj jako .env",
            Self::Ukrainian => "Копіювати як .env",
            Self::Turkish => ".env olarak kopyala",
            Self::Greek => "Αντιγραφή ως .env",
            Self::Hindi => ".env के रूप में कॉपी करें",
            Self::Chinese => "复制为 .env",
            Self::Swedish => "Kopiera som .env",
        }
    }
    pub fn environment_failed(self) -> &'static str {
        match self {
            Self::English => "Couldn't load connection settings. Refresh and try again.",
            Self::Italiano => {
                "Impossibile caricare i dati di connessione. Riprova dopo aver aggiornato."
            }
            Self::Shqip => "Cilësimet nuk u ngarkuan. Provo përsëri pas rifreskimit.",
            Self::Spanish => {
                "No se pudieron cargar los datos de conexión. Reintenta tras actualizar."
            }
            Self::French => {
                "Les paramètres de connexion n'ont pas pu être chargés. Réessayez après actualisation."
            }
            Self::Portuguese => {
                "Não foi possível carregar os dados de ligação. Tente novamente após atualizar."
            }
            Self::Russian => {
                "Не удалось загрузить параметры подключения. Повторите после обновления."
            }
            Self::Polish => {
                "Nie udało się wczytać ustawień połączenia. Spróbuj ponownie po odświeżeniu."
            }
            Self::Ukrainian => {
                "Не вдалося завантажити параметри підключення. Спробуйте після оновлення."
            }
            Self::Turkish => "Bağlantı ayarları yüklenemedi. Yeniledikten sonra tekrar deneyin.",
            Self::Greek => {
                "Οι ρυθμίσεις σύνδεσης δεν φορτώθηκαν. Δοκιμάστε ξανά μετά την ανανέωση."
            }
            Self::Hindi => "कनेक्शन सेटिंग्स लोड नहीं हो सकीं। रीफ़्रेश के बाद फिर से प्रयास करें।",
            Self::Chinese => "无法加载连接设置。刷新后重试。",
            Self::Swedish => {
                "Anslutningsinställningarna kunde inte läsas in. Försök igen efter uppdatering."
            }
        }
    }
    pub fn web_server_label(self) -> &'static str {
        match self {
            Self::English | Self::Shqip => "Web server",
            Self::Italiano => "Server web",
            Self::Spanish | Self::Portuguese => "Servidor web",
            Self::French => "Serveur web",
            Self::Russian | Self::Ukrainian => "Веб-сервер",
            Self::Polish => "Serwer WWW",
            Self::Turkish => "Web sunucusu",
            Self::Greek => "Διακομιστής web",
            Self::Hindi => "वेब सर्वर",
            Self::Chinese => "Web 服务器",
            Self::Swedish => "Webbserver",
        }
    }

    pub fn database_label(self) -> &'static str {
        match self {
            Self::English | Self::Italiano => "Database",
            Self::Shqip => "Baza e të dhënave",
            Self::Spanish => "Base de datos",
            Self::French => "Base de données",
            Self::Portuguese => "Base de dados",
            Self::Russian => "База данных",
            Self::Polish => "Baza danych",
            Self::Ukrainian => "База даних",
            Self::Turkish => "Veritabanı",
            Self::Greek => "Βάση δεδομένων",
            Self::Hindi => "डेटाबेस",
            Self::Chinese => "数据库",
            Self::Swedish => "Databas",
        }
    }

    pub fn cache_label(self) -> &'static str {
        match self {
            Self::English
            | Self::Shqip
            | Self::Italiano
            | Self::French
            | Self::Portuguese
            | Self::Greek
            | Self::Swedish => "Cache",
            Self::Spanish => "Caché",
            Self::Russian => "Кэш",
            Self::Polish => "Pamięć podręczna",
            Self::Ukrainian => "Кеш",
            Self::Turkish => "Önbellek",
            Self::Hindi => "कैश",
            Self::Chinese => "缓存",
        }
    }
    pub fn runtime_availability(self, bundled: bool) -> &'static str {
        if bundled {
            match self {
                Self::English => "included",
                Self::Italiano => "incluso",
                Self::Shqip => "i përfshirë",
                Self::Spanish => "incluido",
                Self::French => "inclus",
                Self::Portuguese => "incluído",
                Self::Russian | Self::Ukrainian => "включено",
                Self::Polish => "w zestawie",
                Self::Turkish => "dahil",
                Self::Greek => "περιλαμβάνεται",
                Self::Hindi => "शामिल",
                Self::Chinese => "已包含",
                Self::Swedish => "ingår",
            }
        } else {
            match self {
                Self::English => "CLI/FPM missing",
                Self::Italiano => "richiede CLI/FPM",
                Self::Shqip => "kërkon CLI/FPM",
                Self::Spanish => "requiere CLI/FPM",
                Self::French => "nécessite CLI/FPM",
                Self::Portuguese => "requer CLI/FPM",
                Self::Russian => "требует CLI/FPM",
                Self::Polish => "wymaga CLI/FPM",
                Self::Ukrainian => "потребує CLI/FPM",
                Self::Turkish => "CLI/FPM gerekir",
                Self::Greek => "απαιτεί CLI/FPM",
                Self::Hindi => "CLI/FPM चाहिए",
                Self::Chinese => "需要 CLI/FPM",
                Self::Swedish => "kräver CLI/FPM",
            }
        }
    }
    pub fn php_version_availability(self, version: &str, bundled: bool) -> &'static str {
        if matches!(version, "8.0" | "8.1") {
            match self {
                Self::English | Self::Italiano => "EOL · legacy",
                Self::Shqip => "EOL · i vjetëruar",
                Self::Spanish => "EOL · heredado",
                Self::French => "EOL · hérité",
                Self::Portuguese => "EOL · legado",
                Self::Russian => "EOL · устаревшая",
                Self::Polish => "EOL · przestarzała",
                Self::Ukrainian => "EOL · застаріла",
                Self::Turkish => "EOL · eski",
                Self::Greek => "EOL · παλαιότερη",
                Self::Hindi => "EOL · पुराना",
                Self::Chinese => "EOL · 旧版",
                Self::Swedish => "EOL · äldre",
            }
        } else {
            self.runtime_availability(bundled)
        }
    }
    pub fn notice_stopped(self) -> &'static str {
        match self {
            Self::English => copy::LOCALWEB_STOPPED,
            Self::Italiano => "Local Web fermato",
            Self::Shqip => "Local Web u ndalua",
            Self::Spanish => "Local Web detenido",
            Self::French => "Local Web arrêté",
            Self::Portuguese => "Local Web parado",
            Self::Russian => "Local Web остановлен",
            Self::Polish => "Local Web zatrzymany",
            Self::Ukrainian => "Local Web зупинено",
            Self::Turkish => "Local Web durduruldu",
            Self::Greek => "Το Local Web σταμάτησε",
            Self::Hindi => "Local Web बंद हो गया",
            Self::Chinese => "Local Web 已停止",
            Self::Swedish => "Local Web stoppat",
        }
    }
    pub fn notice_project_started(self) -> &'static str {
        match self {
            Self::English => "Project started",
            Self::Italiano => "Progetto avviato",
            Self::Shqip => "Projekti u nis",
            Self::Spanish => "Proyecto iniciado",
            Self::French => "Projet démarré",
            Self::Portuguese => "Projeto iniciado",
            Self::Russian => "Проект запущен",
            Self::Polish => "Projekt uruchomiony",
            Self::Ukrainian => "Проєкт запущено",
            Self::Turkish => "Proje başlatıldı",
            Self::Greek => "Το έργο ξεκίνησε",
            Self::Hindi => "प्रोजेक्ट शुरू हुआ",
            Self::Chinese => "项目已启动",
            Self::Swedish => "Projektet startat",
        }
    }
    pub fn notice_project_stopped(self) -> &'static str {
        match self {
            Self::English => "Project stopped",
            Self::Italiano => "Progetto fermato",
            Self::Shqip => "Projekti u ndalua",
            Self::Spanish => "Proyecto detenido",
            Self::French => "Projet arrêté",
            Self::Portuguese => "Projeto parado",
            Self::Russian => "Проект остановлен",
            Self::Polish => "Projekt zatrzymany",
            Self::Ukrainian => "Проєкт зупинено",
            Self::Turkish => "Proje durduruldu",
            Self::Greek => "Το έργο σταμάτησε",
            Self::Hindi => "प्रोजेक्ट बंद हुआ",
            Self::Chinese => "项目已停止",
            Self::Swedish => "Projektet stoppat",
        }
    }
    pub fn notice_project_restarted(self) -> &'static str {
        match self {
            Self::English => "Project restarted",
            Self::Italiano => "Progetto riavviato",
            Self::Shqip => "Projekti u rinis",
            Self::Spanish => "Proyecto reiniciado",
            Self::French => "Projet redémarré",
            Self::Portuguese => "Projeto reiniciado",
            Self::Russian => "Проект перезапущен",
            Self::Polish => "Projekt zrestartowany",
            Self::Ukrainian => "Проєкт перезапущено",
            Self::Turkish => "Proje yeniden başlatıldı",
            Self::Greek => "Το έργο επανεκκινήθηκε",
            Self::Hindi => "प्रोजेक्ट पुनः शुरू हुआ",
            Self::Chinese => "项目已重启",
            Self::Swedish => "Projektet omstartat",
        }
    }
    pub fn notice_project_removed(self) -> &'static str {
        match self {
            Self::English => "Project removed",
            Self::Italiano => "Configurazione del progetto rimossa",
            Self::Shqip => "Konfigurimi i projektit u hoq",
            Self::Spanish => "Configuración del proyecto eliminada",
            Self::French => "Configuration du projet supprimée",
            Self::Portuguese => "Configuração do projeto removida",
            Self::Russian => "Конфигурация проекта удалена",
            Self::Polish => "Konfiguracja projektu usunięta",
            Self::Ukrainian => "Конфігурацію проєкту видалено",
            Self::Turkish => "Proje yapılandırması kaldırıldı",
            Self::Greek => "Η ρύθμιση του έργου αφαιρέθηκε",
            Self::Hindi => "प्रोजेक्ट कॉन्फ़िगरेशन हटाया गया",
            Self::Chinese => "项目配置已移除",
            Self::Swedish => "Projektkonfigurationen borttagen",
        }
    }
    pub fn project_options(self, worker: bool, cron: usize, mail: bool, autostart: bool) -> String {
        let yes = match self {
            Self::English => "enabled",
            Self::Italiano => "attivo",
            Self::Shqip => "aktiv",
            Self::Spanish => "activo",
            Self::French => "actif",
            Self::Portuguese => "ativo",
            Self::Russian => "вкл",
            Self::Polish => "wł",
            Self::Ukrainian => "увімк",
            Self::Turkish => "açık",
            Self::Greek => "ενεργό",
            Self::Hindi => "चालू",
            Self::Chinese => "开",
            Self::Swedish => "på",
        };
        let no = match self {
            Self::English => "disabled",
            Self::Italiano => "disattivo",
            Self::Shqip => "joaktiv",
            Self::Spanish => "inactivo",
            Self::French => "inactif",
            Self::Portuguese => "inativo",
            Self::Russian => "выкл",
            Self::Polish => "wył",
            Self::Ukrainian => "вимк",
            Self::Turkish => "kapalı",
            Self::Greek => "ανενεργό",
            Self::Hindi => "बंद",
            Self::Chinese => "关",
            Self::Swedish => "av",
        };
        if self == Self::English {
            return format!(
                "{}: {} · Scheduled tasks: {cron} · Mailpit: {} · Autostart: {}",
                copy::WORKER,
                if worker { yes } else { no },
                if mail { yes } else { no },
                if autostart { yes } else { no }
            );
        }
        format!(
            "{}: {} · Cron: {cron} · Mailpit: {} · {}: {}",
            self.supervisor_title(),
            if worker { yes } else { no },
            if mail { yes } else { no },
            self.autostart_label(),
            if autostart { yes } else { no }
        )
    }

    // Shell integration settings.

    pub fn settings_shell_title(self) -> &'static str {
        match self {
            Self::English => "Shell integration",
            Self::Italiano => "Integrazione shell",
            Self::Shqip => "Integrimi i shell-it",
            Self::Spanish => "Integración con la shell",
            Self::French => "Intégration au shell",
            Self::Portuguese => "Integração com o shell",
            Self::Russian => "Интеграция с оболочкой",
            Self::Polish => "Integracja z powłoką",
            Self::Ukrainian => "Інтеграція з оболонкою",
            Self::Turkish => "Kabuk entegrasyonu",
            Self::Greek => "Ενσωμάτωση κελύφους",
            Self::Hindi => "शेल इंटीग्रेशन",
            Self::Chinese => "Shell 集成",
            Self::Swedish => "Skalsintegration",
        }
    }

    pub fn settings_shell_body(self) -> &'static str {
        match self {
            Self::English => {
                "Run php, composer, node, npm and npx with the versions of the project containing the current folder."
            }
            Self::Italiano => {
                "Esegui php, composer, node, npm e npx con le versioni del progetto che contiene la cartella corrente."
            }
            Self::Shqip => {
                "Ekzekuto php, composer, node, npm dhe npx me versionet e projektit që përmban dosjen aktuale."
            }
            Self::Spanish => {
                "Ejecuta php, composer, node, npm y npx con las versiones del proyecto que contiene la carpeta actual."
            }
            Self::French => {
                "Exécutez php, composer, node, npm et npx avec les versions du projet qui contient le dossier courant."
            }
            Self::Portuguese => {
                "Execute php, composer, node, npm e npx com as versões do projeto que contém a pasta atual."
            }
            Self::Russian => {
                "Запускайте php, composer, node, npm и npx с версиями проекта, содержащего текущую папку."
            }
            Self::Polish => {
                "Uruchamiaj php, composer, node, npm i npx w wersjach projektu zawierającego bieżący folder."
            }
            Self::Ukrainian => {
                "Запускайте php, composer, node, npm і npx з версіями проєкту, що містить поточну теку."
            }
            Self::Turkish => {
                "Geçerli klasörü içeren projenin sürümleriyle php, composer, node, npm ve npx çalıştırın."
            }
            Self::Greek => {
                "Εκτελέστε php, composer, node, npm και npx με τις εκδόσεις του έργου που περιέχει τον τρέχοντα φάκελο."
            }
            Self::Hindi => {
                "वर्तमान फ़ोल्डर वाले प्रोजेक्ट के संस्करणों के साथ php, composer, node, npm और npx चलाएँ।"
            }
            Self::Chinese => "使用当前文件夹所属项目的版本运行 php、composer、node、npm 和 npx。",
            Self::Swedish => {
                "Kör php, composer, node, npm och npx med versionerna från projektet som innehåller aktuell mapp."
            }
        }
    }

    pub fn settings_shell_active(self) -> &'static str {
        match self {
            Self::English | Self::French => "Active",
            Self::Italiano => "Attiva",
            Self::Shqip => "Aktive",
            Self::Spanish => "Activa",
            Self::Portuguese => "Ativa",
            Self::Russian | Self::Ukrainian => "Активна",
            Self::Polish => "Aktywna",
            Self::Turkish => "Etkin",
            Self::Greek => "Ενεργή",
            Self::Hindi => "सक्रिय",
            Self::Chinese => "已启用",
            Self::Swedish => "Aktiv",
        }
    }

    pub fn settings_shell_inactive(self) -> &'static str {
        match self {
            Self::English => "Not installed",
            Self::Italiano => "Non installata",
            Self::Shqip => "Nuk është instaluar",
            Self::Spanish => "No instalada",
            Self::French => "Non installée",
            Self::Portuguese => "Não instalada",
            Self::Russian => "Не установлена",
            Self::Polish => "Nie zainstalowano",
            Self::Ukrainian => "Не встановлено",
            Self::Turkish => "Kurulmadı",
            Self::Greek => "Δεν έχει εγκατασταθεί",
            Self::Hindi => "इंस्टॉल नहीं है",
            Self::Chinese => "未安装",
            Self::Swedish => "Inte installerad",
        }
    }

    pub fn settings_shell_incomplete(self) -> &'static str {
        match self {
            Self::English => "Needs repair",
            Self::Italiano => "Da riparare",
            Self::Shqip => "Kërkon riparim",
            Self::Spanish => "Necesita reparación",
            Self::French => "À réparer",
            Self::Portuguese => "Precisa de reparo",
            Self::Russian => "Требует восстановления",
            Self::Polish => "Wymaga naprawy",
            Self::Ukrainian => "Потребує відновлення",
            Self::Turkish => "Onarım gerekiyor",
            Self::Greek => "Χρειάζεται επιδιόρθωση",
            Self::Hindi => "मरम्मत आवश्यक",
            Self::Chinese => "需要修复",
            Self::Swedish => "Behöver repareras",
        }
    }

    pub fn settings_shell_new_terminal(self) -> &'static str {
        match self {
            Self::English => "Installed — open a new terminal",
            Self::Italiano => "Installata — apri un nuovo terminale",
            Self::Shqip => "Instaluar — hap një terminal të ri",
            Self::Spanish => "Instalada: abre un terminal nuevo",
            Self::French => "Installée — ouvrez un nouveau terminal",
            Self::Portuguese => "Instalada — abra um novo terminal",
            Self::Russian => "Установлена — откройте новый терминал",
            Self::Polish => "Zainstalowana — otwórz nowy terminal",
            Self::Ukrainian => "Встановлено — відкрийте новий термінал",
            Self::Turkish => "Kuruldu — yeni bir terminal açın",
            Self::Greek => "Εγκαταστάθηκε — ανοίξτε νέο τερματικό",
            Self::Hindi => "इंस्टॉल है — नया टर्मिनल खोलें",
            Self::Chinese => "已安装 — 请打开新终端",
            Self::Swedish => "Installerad — öppna en ny terminal",
        }
    }

    pub fn settings_shell_checking(self) -> &'static str {
        match self {
            Self::English => "Checking",
            Self::Italiano => "Verifica in corso",
            Self::Shqip => "Duke kontrolluar",
            Self::Spanish => "Comprobando",
            Self::French => "Vérification",
            Self::Portuguese => "Verificando",
            Self::Russian => "Проверка",
            Self::Polish => "Sprawdzanie",
            Self::Ukrainian => "Перевірка",
            Self::Turkish => "Kontrol ediliyor",
            Self::Greek => "Έλεγχος",
            Self::Hindi => "जाँच हो रही है",
            Self::Chinese => "正在检查",
            Self::Swedish => "Kontrollerar",
        }
    }

    pub fn settings_shell_unavailable(self) -> &'static str {
        match self {
            Self::English => "Status unavailable",
            Self::Italiano => "Stato non disponibile",
            Self::Shqip => "Statusi i padisponueshëm",
            Self::Spanish => "Estado no disponible",
            Self::French => "État indisponible",
            Self::Portuguese => "Estado indisponível",
            Self::Russian => "Состояние недоступно",
            Self::Polish => "Stan niedostępny",
            Self::Ukrainian => "Стан недоступний",
            Self::Turkish => "Durum kullanılamıyor",
            Self::Greek => "Η κατάσταση δεν είναι διαθέσιμη",
            Self::Hindi => "स्थिति उपलब्ध नहीं",
            Self::Chinese => "状态不可用",
            Self::Swedish => "Statusen är inte tillgänglig",
        }
    }

    pub fn settings_shell_ready_body(self) -> &'static str {
        match self {
            Self::English => {
                "Inside a project folder, php, composer, node, npm and npx use the project versions. Outside projects, the system tools are used."
            }
            Self::Italiano => {
                "Dentro la cartella di un progetto, php, composer, node, npm e npx usano le versioni del progetto. Fuori dai progetti vengono usati gli strumenti di sistema."
            }
            Self::Shqip => {
                "Brenda dosjes së projektit, php, composer, node, npm dhe npx përdorin versionet e projektit. Jashtë projekteve përdoren mjetet e sistemit."
            }
            Self::Spanish => {
                "Dentro de la carpeta de un proyecto, php, composer, node, npm y npx usan las versiones del proyecto. Fuera de los proyectos se usan las herramientas del sistema."
            }
            Self::French => {
                "Dans le dossier d’un projet, php, composer, node, npm et npx utilisent les versions du projet. Hors des projets, les outils du système sont utilisés."
            }
            Self::Portuguese => {
                "Dentro da pasta de um projeto, php, composer, node, npm e npx usam as versões do projeto. Fora dos projetos, são usadas as ferramentas do sistema."
            }
            Self::Russian => {
                "В папке проекта php, composer, node, npm и npx используют версии проекта. Вне проектов используются системные инструменты."
            }
            Self::Polish => {
                "W folderze projektu php, composer, node, npm i npx używają wersji projektu. Poza projektami używane są narzędzia systemowe."
            }
            Self::Ukrainian => {
                "У теці проєкту php, composer, node, npm і npx використовують версії проєкту. Поза проєктами використовуються системні інструменти."
            }
            Self::Turkish => {
                "Bir proje klasöründe php, composer, node, npm ve npx projenin sürümlerini kullanır. Projelerin dışında sistem araçları kullanılır."
            }
            Self::Greek => {
                "Στον φάκελο ενός έργου, τα php, composer, node, npm και npx χρησιμοποιούν τις εκδόσεις του έργου. Εκτός έργων χρησιμοποιούνται τα εργαλεία του συστήματος."
            }
            Self::Hindi => {
                "किसी प्रोजेक्ट फ़ोल्डर में php, composer, node, npm और npx प्रोजेक्ट के संस्करणों का उपयोग करते हैं। प्रोजेक्ट के बाहर सिस्टम टूल का उपयोग होता है।"
            }
            Self::Chinese => {
                "在项目文件夹中，php、composer、node、npm 和 npx 使用项目配置的版本。项目之外使用系统工具。"
            }
            Self::Swedish => {
                "I en projektmapp använder php, composer, node, npm och npx projektets versioner. Utanför projekt används systemverktygen."
            }
        }
    }

    pub fn settings_shell_reload_body(self) -> &'static str {
        match self {
            Self::English => {
                "The shims are installed. Open a new terminal to load them in that session."
            }
            Self::Italiano => {
                "Gli shim sono installati. Apri un nuovo terminale per caricarli in quella sessione."
            }
            Self::Shqip => {
                "Shim-t janë instaluar. Hap një terminal të ri për t'i ngarkuar në atë sesion."
            }
            Self::Spanish => {
                "Los shims están instalados. Abre un terminal nuevo para cargarlos en esa sesión."
            }
            Self::French => {
                "Les shims sont installés. Ouvrez un nouveau terminal pour les charger dans cette session."
            }
            Self::Portuguese => {
                "Os shims estão instalados. Abra um novo terminal para carregá-los nessa sessão."
            }
            Self::Russian => {
                "Шимы установлены. Откройте новый терминал, чтобы загрузить их в этом сеансе."
            }
            Self::Polish => {
                "Shimy są zainstalowane. Otwórz nowy terminal, aby załadować je w tej sesji."
            }
            Self::Ukrainian => {
                "Шими встановлено. Відкрийте новий термінал, щоб завантажити їх у цьому сеансі."
            }
            Self::Turkish => "Shim'ler kuruldu. Bu oturumda yüklemek için yeni bir terminal açın.",
            Self::Greek => {
                "Τα shims έχουν εγκατασταθεί. Ανοίξτε νέο τερματικό για να φορτωθούν σε αυτή τη συνεδρία."
            }
            Self::Hindi => "शिम इंस्टॉल हैं। उस सत्र में लोड करने के लिए नया टर्मिनल खोलें।",
            Self::Chinese => "Shim 已安装。请打开新终端以在该会话中加载。",
            Self::Swedish => {
                "Shimarna är installerade. Öppna en ny terminal för att läsa in dem i den sessionen."
            }
        }
    }

    pub fn settings_shell_inactive_body(self) -> &'static str {
        match self {
            Self::English => {
                "Install the shims to run project tools from any terminal without a localweb prefix. Setup installs them by default."
            }
            Self::Italiano => {
                "Installa gli shim per usare gli strumenti del progetto da qualsiasi terminale senza il prefisso localweb. Il setup li installa per impostazione predefinita."
            }
            Self::Shqip => {
                "Instalo shim-t për të përdorur mjetet e projektit nga çdo terminal pa prefiksin localweb. Konfigurimi fillestar i instalon ato si parazgjedhje."
            }
            Self::Spanish => {
                "Instala los shims para usar las herramientas del proyecto desde cualquier terminal sin el prefijo localweb. La configuración inicial los instala de forma predeterminada."
            }
            Self::French => {
                "Installez les shims pour utiliser les outils du projet depuis n’importe quel terminal sans le préfixe localweb. La configuration initiale les installe par défaut."
            }
            Self::Portuguese => {
                "Instale os shims para usar as ferramentas do projeto em qualquer terminal sem o prefixo localweb. A configuração inicial os instala por padrão."
            }
            Self::Russian => {
                "Установите шимы, чтобы запускать инструменты проекта из любого терминала без префикса localweb. Первичная настройка устанавливает их по умолчанию."
            }
            Self::Polish => {
                "Zainstaluj shimy, aby używać narzędzi projektu z dowolnego terminala bez prefiksu localweb. Konfiguracja wstępna instaluje je domyślnie."
            }
            Self::Ukrainian => {
                "Встановіть шими, щоб запускати інструменти проєкту з будь-якого термінала без префікса localweb. Початкове налаштування встановлює їх типово."
            }
            Self::Turkish => {
                "Proje araçlarını localweb öneki olmadan her terminalden çalıştırmak için shim'leri kurun. İlk kurulum bunları varsayılan olarak kurar."
            }
            Self::Greek => {
                "Εγκαταστήστε τα shims για να χρησιμοποιείτε τα εργαλεία του έργου από οποιοδήποτε τερματικό χωρίς το πρόθεμα localweb. Η αρχική ρύθμιση τα εγκαθιστά από προεπιλογή."
            }
            Self::Hindi => {
                "localweb उपसर्ग के बिना किसी भी टर्मिनल से प्रोजेक्ट टूल चलाने के लिए शिम इंस्टॉल करें। सेटअप उन्हें डिफ़ॉल्ट रूप से इंस्टॉल करता है।"
            }
            Self::Chinese => {
                "安装 Shim 后，可在任意终端运行项目工具，无需 localweb 前缀。初始设置会默认安装。"
            }
            Self::Swedish => {
                "Installera shimarna för att köra projektverktyg från vilken terminal som helst utan localweb-prefixet. Den inledande konfigurationen installerar dem som standard."
            }
        }
    }

    pub fn settings_shell_install(self) -> &'static str {
        match self {
            Self::English => "Install shell integration",
            Self::Italiano => "Installa integrazione shell",
            Self::Shqip => "Instalo integrimin e shell-it",
            Self::Spanish => "Instalar integración con la shell",
            Self::French => "Installer l’intégration au shell",
            Self::Portuguese => "Instalar integração com o shell",
            Self::Russian => "Установить интеграцию с оболочкой",
            Self::Polish => "Zainstaluj integrację z powłoką",
            Self::Ukrainian => "Встановити інтеграцію з оболонкою",
            Self::Turkish => "Kabuk entegrasyonunu kur",
            Self::Greek => "Εγκατάσταση ενσωμάτωσης κελύφους",
            Self::Hindi => "शेल इंटीग्रेशन इंस्टॉल करें",
            Self::Chinese => "安装 Shell 集成",
            Self::Swedish => "Installera skalsintegration",
        }
    }

    pub fn settings_shell_reinstall(self) -> &'static str {
        match self {
            Self::English => "Reinstall",
            Self::Italiano => "Reinstalla",
            Self::Shqip => "Rinstalo",
            Self::Spanish | Self::Portuguese => "Reinstalar",
            Self::French => "Réinstaller",
            Self::Russian => "Переустановить",
            Self::Polish => "Zainstaluj ponownie",
            Self::Ukrainian => "Перевстановити",
            Self::Turkish => "Yeniden kur",
            Self::Greek => "Επανεγκατάσταση",
            Self::Hindi => "फिर से इंस्टॉल करें",
            Self::Chinese => "重新安装",
            Self::Swedish => "Installera om",
        }
    }

    pub fn settings_shell_remove(self) -> &'static str {
        match self {
            Self::English => "Remove integration",
            Self::Italiano => "Rimuovi integrazione",
            Self::Shqip => "Hiq integrimin",
            Self::Spanish => "Quitar integración",
            Self::French => "Supprimer l’intégration",
            Self::Portuguese => "Remover integração",
            Self::Russian => "Удалить интеграцию",
            Self::Polish => "Usuń integrację",
            Self::Ukrainian => "Видалити інтеграцію",
            Self::Turkish => "Entegrasyonu kaldır",
            Self::Greek => "Αφαίρεση ενσωμάτωσης",
            Self::Hindi => "इंटीग्रेशन हटाएँ",
            Self::Chinese => "移除集成",
            Self::Swedish => "Ta bort integration",
        }
    }

    pub fn settings_shell_shim_dir(self) -> &'static str {
        match self {
            Self::English => "Shim folder",
            Self::Italiano => "Cartella shim",
            Self::Shqip => "Dosja e shim-eve",
            Self::Spanish => "Carpeta de shims",
            Self::French => "Dossier des shims",
            Self::Portuguese => "Pasta dos shims",
            Self::Russian => "Папка шимов",
            Self::Polish => "Folder shimów",
            Self::Ukrainian => "Тека шимів",
            Self::Turkish => "Shim klasörü",
            Self::Greek => "Φάκελος shims",
            Self::Hindi => "शिम फ़ोल्डर",
            Self::Chinese => "Shim 文件夹",
            Self::Swedish => "Shimmapp",
        }
    }

    pub fn settings_shell_startup_file(self) -> &'static str {
        match self {
            Self::English => "Startup file",
            Self::Italiano => "File di avvio",
            Self::Shqip => "Skedari i nisjes",
            Self::Spanish => "Archivo de inicio",
            Self::French => "Fichier de démarrage",
            Self::Portuguese => "Arquivo de inicialização",
            Self::Russian => "Файл запуска",
            Self::Polish => "Plik startowy",
            Self::Ukrainian => "Файл запуску",
            Self::Turkish => "Başlangıç dosyası",
            Self::Greek => "Αρχείο εκκίνησης",
            Self::Hindi => "स्टार्टअप फ़ाइल",
            Self::Chinese => "启动文件",
            Self::Swedish => "Startfil",
        }
    }

    pub fn settings_shell_user_path(self) -> &'static str {
        match self {
            Self::English => "User PATH",
            Self::Italiano => "PATH utente",
            Self::Shqip => "PATH i përdoruesit",
            Self::Spanish => "PATH del usuario",
            Self::French => "PATH utilisateur",
            Self::Portuguese => "PATH do usuário",
            Self::Russian => "PATH пользователя",
            Self::Polish => "PATH użytkownika",
            Self::Ukrainian => "PATH користувача",
            Self::Turkish => "Kullanıcı PATH'i",
            Self::Greek => "PATH χρήστη",
            Self::Hindi => "उपयोगकर्ता PATH",
            Self::Chinese => "用户 PATH",
            Self::Swedish => "Användarens PATH",
        }
    }

    pub fn settings_shell_path_now(self) -> &'static str {
        match self {
            Self::English => "This session",
            Self::Italiano => "Questa sessione",
            Self::Shqip => "Ky sesion",
            Self::Spanish => "Esta sesión",
            Self::French => "Cette session",
            Self::Portuguese => "Esta sessão",
            Self::Russian => "Этот сеанс",
            Self::Polish => "Ta sesja",
            Self::Ukrainian => "Цей сеанс",
            Self::Turkish => "Bu oturum",
            Self::Greek => "Αυτή η συνεδρία",
            Self::Hindi => "यह सत्र",
            Self::Chinese => "当前会话",
            Self::Swedish => "Den här sessionen",
        }
    }

    pub fn settings_shell_loaded(self) -> &'static str {
        match self {
            Self::English => "Loaded",
            Self::Italiano => "Caricato",
            Self::Shqip => "I ngarkuar",
            Self::Spanish => "Cargado",
            Self::French => "Chargé",
            Self::Portuguese => "Carregado",
            Self::Russian => "Загружен",
            Self::Polish => "Załadowany",
            Self::Ukrainian => "Завантажено",
            Self::Turkish => "Yüklendi",
            Self::Greek => "Φορτώθηκε",
            Self::Hindi => "लोड है",
            Self::Chinese => "已加载",
            Self::Swedish => "Inläst",
        }
    }

    pub fn settings_shell_not_loaded(self) -> &'static str {
        match self {
            Self::English => "Not loaded",
            Self::Italiano => "Non caricato",
            Self::Shqip => "Nuk është ngarkuar",
            Self::Spanish => "No cargado",
            Self::French => "Non chargé",
            Self::Portuguese => "Não carregado",
            Self::Russian => "Не загружен",
            Self::Polish => "Nie załadowany",
            Self::Ukrainian => "Не завантажено",
            Self::Turkish => "Yüklenmedi",
            Self::Greek => "Δεν φορτώθηκε",
            Self::Hindi => "लोड नहीं है",
            Self::Chinese => "未加载",
            Self::Swedish => "Inte inläst",
        }
    }

    pub fn settings_shell_read_error(self) -> &'static str {
        match self {
            Self::English => "Could not read the shell integration status",
            Self::Italiano => "Impossibile leggere lo stato dell'integrazione shell",
            Self::Shqip => "Statusi i integrimit të shell-it nuk mund të lexohej",
            Self::Spanish => "No se pudo leer el estado de la integración con la shell",
            Self::French => "Impossible de lire l’état de l’intégration au shell",
            Self::Portuguese => "Não foi possível ler o estado da integração com o shell",
            Self::Russian => "Не удалось прочитать состояние интеграции с оболочкой",
            Self::Polish => "Nie można odczytać stanu integracji z powłoką",
            Self::Ukrainian => "Не вдалося прочитати стан інтеграції з оболонкою",
            Self::Turkish => "Kabuk entegrasyonu durumu okunamadı",
            Self::Greek => "Δεν ήταν δυνατή η ανάγνωση της κατάστασης ενσωμάτωσης κελύφους",
            Self::Hindi => "शेल इंटीग्रेशन स्थिति पढ़ी नहीं जा सकी",
            Self::Chinese => "无法读取 Shell 集成状态",
            Self::Swedish => "Det gick inte att läsa skalsintegrationens status",
        }
    }

    pub fn settings_shell_remove_title(self) -> &'static str {
        match self {
            Self::English => "Remove shell integration?",
            Self::Italiano => "Rimuovere l'integrazione shell?",
            Self::Shqip => "Të hiqet integrimi i shell-it?",
            Self::Spanish => "¿Quitar la integración con la shell?",
            Self::French => "Supprimer l’intégration au shell ?",
            Self::Portuguese => "Remover a integração com o shell?",
            Self::Russian => "Удалить интеграцию с оболочкой?",
            Self::Polish => "Usunąć integrację z powłoką?",
            Self::Ukrainian => "Видалити інтеграцію з оболонкою?",
            Self::Turkish => "Kabuk entegrasyonu kaldırılsın mı?",
            Self::Greek => "Αφαίρεση της ενσωμάτωσης κελύφους;",
            Self::Hindi => "शेल इंटीग्रेशन हटाएँ?",
            Self::Chinese => "移除 Shell 集成？",
            Self::Swedish => "Ta bort skalsintegrationen?",
        }
    }

    pub fn settings_shell_remove_body(self) -> &'static str {
        match self {
            Self::English => {
                "The shims and the Local Web block in the shell startup file will be removed. Project runtimes remain available through localweb commands and the desktop app."
            }
            Self::Italiano => {
                "Verranno rimossi gli shim e il blocco Local Web nel file di avvio della shell. I runtime dei progetti restano disponibili tramite i comandi localweb e l'app desktop."
            }
            Self::Shqip => {
                "Shim-t dhe blloku Local Web në skedarin e nisjes së shell-it do të hiqen. Runtime-t e projekteve mbeten të disponueshme përmes komandave localweb dhe aplikacionit desktop."
            }
            Self::Spanish => {
                "Se quitarán los shims y el bloque de Local Web del archivo de inicio de la shell. Los runtimes de los proyectos siguen disponibles mediante los comandos localweb y la aplicación de escritorio."
            }
            Self::French => {
                "Les shims et le bloc Local Web du fichier de démarrage du shell seront supprimés. Les runtimes des projets restent disponibles via les commandes localweb et l’application de bureau."
            }
            Self::Portuguese => {
                "Os shims e o bloco Local Web no arquivo de inicialização do shell serão removidos. Os runtimes dos projetos continuam disponíveis pelos comandos localweb e pelo aplicativo desktop."
            }
            Self::Russian => {
                "Шимы и блок Local Web в файле запуска оболочки будут удалены. Среды проектов останутся доступны через команды localweb и настольное приложение."
            }
            Self::Polish => {
                "Shimy i blok Local Web w pliku startowym powłoki zostaną usunięte. Środowiska projektów pozostaną dostępne przez polecenia localweb i aplikację desktopową."
            }
            Self::Ukrainian => {
                "Шими та блок Local Web у файлі запуску оболонки буде видалено. Середовища проєктів залишаться доступними через команди localweb і настільний застосунок."
            }
            Self::Turkish => {
                "Shim'ler ve kabuk başlangıç dosyasındaki Local Web bloğu kaldırılacak. Proje çalışma ortamları localweb komutları ve masaüstü uygulamasıyla kullanılabilir kalır."
            }
            Self::Greek => {
                "Τα shims και το μπλοκ Local Web στο αρχείο εκκίνησης του κελύφους θα αφαιρεθούν. Τα περιβάλλοντα έργων παραμένουν διαθέσιμα μέσω εντολών localweb και της εφαρμογής επιφάνειας εργασίας."
            }
            Self::Hindi => {
                "शिम और शेल स्टार्टअप फ़ाइल में Local Web ब्लॉक हटा दिए जाएँगे। प्रोजेक्ट रनटाइम localweb कमांड और डेस्कटॉप ऐप से उपलब्ध रहेंगे।"
            }
            Self::Chinese => {
                "将移除 Shim 以及 Shell 启动文件中的 Local Web 区块。项目运行时仍可通过 localweb 命令和桌面应用使用。"
            }
            Self::Swedish => {
                "Shimarna och Local Web-blocket i skalets startfil tas bort. Projektens körmiljöer är fortfarande tillgängliga via localweb-kommandon och skrivbordsappen."
            }
        }
    }

    pub fn notice_shell_installed(self) -> &'static str {
        match self {
            Self::English => "Shell integration installed. Open a new terminal to use it.",
            Self::Italiano => "Integrazione shell installata. Apri un nuovo terminale per usarla.",
            Self::Shqip => {
                "Integrimi i shell-it u instalua. Hap një terminal të ri për ta përdorur."
            }
            Self::Spanish => {
                "Integración con la shell instalada. Abre un terminal nuevo para usarla."
            }
            Self::French => {
                "Intégration au shell installée. Ouvrez un nouveau terminal pour l’utiliser."
            }
            Self::Portuguese => {
                "Integração com o shell instalada. Abra um novo terminal para usá-la."
            }
            Self::Russian => {
                "Интеграция с оболочкой установлена. Откройте новый терминал, чтобы использовать её."
            }
            Self::Polish => {
                "Integracja z powłoką zainstalowana. Otwórz nowy terminal, aby jej użyć."
            }
            Self::Ukrainian => {
                "Інтеграцію з оболонкою встановлено. Відкрийте новий термінал, щоб скористатися нею."
            }
            Self::Turkish => "Kabuk entegrasyonu kuruldu. Kullanmak için yeni bir terminal açın.",
            Self::Greek => {
                "Η ενσωμάτωση κελύφους εγκαταστάθηκε. Ανοίξτε νέο τερματικό για να τη χρησιμοποιήσετε."
            }
            Self::Hindi => "शेल इंटीग्रेशन इंस्टॉल हो गया। उपयोग के लिए नया टर्मिनल खोलें।",
            Self::Chinese => "Shell 集成已安装。请打开新终端以使用。",
            Self::Swedish => {
                "Skalsintegrationen installerades. Öppna en ny terminal för att använda den."
            }
        }
    }

    pub fn notice_shell_removed(self) -> &'static str {
        match self {
            Self::English => "Shell integration removed.",
            Self::Italiano => "Integrazione shell rimossa.",
            Self::Shqip => "Integrimi i shell-it u hoq.",
            Self::Spanish => "Integración con la shell eliminada.",
            Self::French => "Intégration au shell supprimée.",
            Self::Portuguese => "Integração com o shell removida.",
            Self::Russian => "Интеграция с оболочкой удалена.",
            Self::Polish => "Integracja z powłoką usunięta.",
            Self::Ukrainian => "Інтеграцію з оболонкою видалено.",
            Self::Turkish => "Kabuk entegrasyonu kaldırıldı.",
            Self::Greek => "Η ενσωμάτωση κελύφους αφαιρέθηκε.",
            Self::Hindi => "शेल इंटीग्रेशन हटा दिया गया।",
            Self::Chinese => "Shell 集成已移除。",
            Self::Swedish => "Skalsintegrationen togs bort.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn language_badges_are_unique_two_letter_codes() {
        let badges = Lang::ALL
            .into_iter()
            .map(Lang::initials)
            .collect::<BTreeSet<_>>();
        assert_eq!(badges.len(), Lang::ALL.len());
        for badge in badges {
            assert_eq!(badge.len(), 2, "badge {badge:?} must have two letters");
            assert!(
                badge.chars().all(|letter| letter.is_ascii_uppercase()),
                "badge {badge:?} must use ASCII uppercase letters"
            );
        }
    }

    #[test]
    fn english_marks_running_projects_as_active() {
        assert_eq!(Lang::English.badge_active(), "Active");
    }
}
