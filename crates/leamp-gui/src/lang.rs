//! Interface languages shown in the rail language select.
//!
//! Interface copy lives here; product names and technical details keep their original spelling.
//! Language codes persist in a plain text file so no new dependencies are needed. Persian and
//! Urdu wait until the text engine supports RTL/bidi layout.

use leamp_core::{Cache, Database, Profile, copy};
use std::{fs, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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

#[allow(
    clippy::match_same_arms,
    reason = "translation entries may legitimately share a spelling across languages"
)]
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
            self.configure_leamp()
        }
    }

    pub fn setup_body(self) -> &'static str {
        match self {
            Self::English => "Set up LEAMP to run your projects.",
            Self::Italiano => "Configura LEAMP per avviare i progetti.",
            Self::Shqip => "Konfiguro LEAMP për të nisur projektet.",
            Self::Spanish => "Configura LEAMP para ejecutar tus proyectos.",
            Self::French => "Configurez LEAMP pour lancer vos projets.",
            Self::Portuguese => "Configure o LEAMP para executar os seus projetos.",
            Self::Russian => "Настройте LEAMP, чтобы запускать проекты.",
            Self::Polish => "Skonfiguruj LEAMP, aby uruchamiać projekty.",
            Self::Ukrainian => "Налаштуйте LEAMP, щоб запускати проєкти.",
            Self::Turkish => "Projeleri çalıştırmak için LEAMP’i kurun.",
            Self::Greek => "Ρυθμίστε το LEAMP για να εκτελέσετε έργα.",
            Self::Hindi => "प्रोजेक्ट चलाने के लिए LEAMP सेट अप करें।",
            Self::Chinese => "设置 LEAMP 以运行项目。",
            Self::Swedish => "Konfigurera LEAMP för att köra projekt.",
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
            Self::Italiano => "LEAMP connesso",
            Self::Shqip => "LEAMP i lidhur",
            Self::Spanish => "LEAMP conectado",
            Self::French => "LEAMP connecté",
            Self::Portuguese => "LEAMP ligado",
            Self::Russian => "LEAMP подключён",
            Self::Polish => "LEAMP połączony",
            Self::Ukrainian => "LEAMP під'єднано",
            Self::Turkish => "LEAMP bağlı",
            Self::Greek => "LEAMP συνδεδεμένο",
            Self::Hindi => "LEAMP जुड़ा है",
            Self::Chinese => "LEAMP 已连接",
            Self::Swedish => "LEAMP ansluten",
        }
    }

    pub fn nav_stopped(self) -> &'static str {
        match self {
            Self::English => copy::STOPPED,
            Self::Italiano => "LEAMP fermo",
            Self::Shqip => "LEAMP i ndaluar",
            Self::Spanish => "LEAMP detenido",
            Self::French => "LEAMP arrêté",
            Self::Portuguese => "LEAMP parado",
            Self::Russian => "LEAMP остановлен",
            Self::Polish => "LEAMP zatrzymany",
            Self::Ukrainian => "LEAMP зупинено",
            Self::Turkish => "LEAMP durduruldu",
            Self::Greek => "LEAMP σταματημένο",
            Self::Hindi => "LEAMP बंद है",
            Self::Chinese => "LEAMP 已停止",
            Self::Swedish => "LEAMP stoppat",
        }
    }

    // Global actions.

    pub fn stop_leamp(self) -> &'static str {
        match self {
            Self::English => "Stop LEAMP",
            Self::Italiano => "Ferma LEAMP",
            Self::Shqip => "Ndalo LEAMP",
            Self::Spanish => "Detener LEAMP",
            Self::French => "Arrêter LEAMP",
            Self::Portuguese => "Parar o LEAMP",
            Self::Russian => "Остановить LEAMP",
            Self::Polish => "Zatrzymaj LEAMP",
            Self::Ukrainian => "Зупинити LEAMP",
            Self::Turkish => "LEAMP'i durdur",
            Self::Greek => "Διακοπή LEAMP",
            Self::Hindi => "LEAMP बंद करें",
            Self::Chinese => "停止 LEAMP",
            Self::Swedish => "Stoppa LEAMP",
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

    pub fn start_leamp(self) -> &'static str {
        match self {
            Self::English => "Start LEAMP",
            Self::Italiano => "Avvia LEAMP",
            Self::Shqip => "Nis LEAMP",
            Self::Spanish => "Iniciar LEAMP",
            Self::French => "Démarrer LEAMP",
            Self::Portuguese => "Iniciar o LEAMP",
            Self::Russian => "Запустить LEAMP",
            Self::Polish => "Uruchom LEAMP",
            Self::Ukrainian => "Запустити LEAMP",
            Self::Turkish => "LEAMP'i başlat",
            Self::Greek => "Εκκίνηση LEAMP",
            Self::Hindi => "LEAMP शुरू करें",
            Self::Chinese => "启动 LEAMP",
            Self::Swedish => "Starta LEAMP",
        }
    }

    pub fn configure_leamp(self) -> &'static str {
        match self {
            Self::English => "Set up LEAMP",
            Self::Italiano => "Configura LEAMP",
            Self::Shqip => "Konfiguro LEAMP",
            Self::Spanish => "Configurar LEAMP",
            Self::French => "Configurer LEAMP",
            Self::Portuguese => "Configurar o LEAMP",
            Self::Russian => "Настроить LEAMP",
            Self::Polish => "Skonfiguruj LEAMP",
            Self::Ukrainian => "Налаштувати LEAMP",
            Self::Turkish => "LEAMP'i ayarla",
            Self::Greek => "Ρύθμιση LEAMP",
            Self::Hindi => "LEAMP सेट अप करें",
            Self::Chinese => "设置 LEAMP",
            Self::Swedish => "Ställ in LEAMP",
        }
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
                "Trust LEAMP's certificate for HTTPS. Your system may ask for permission."
            }
            Self::Italiano => {
                "Rendi attendibile il certificato di sviluppo LEAMP. Il sistema può chiedere l'autorizzazione."
            }
            Self::Shqip => {
                "Beso certifikatën e zhvillimit LEAMP. Sistemi mund të kërkojë autorizim."
            }
            Self::Spanish => {
                "Confía en el certificado de desarrollo de LEAMP. Tu sistema puede pedir autorización."
            }
            Self::French => {
                "Faites confiance au certificat de développement LEAMP. Votre système peut demander une autorisation."
            }
            Self::Portuguese => {
                "Confie no certificado de desenvolvimento do LEAMP. O sistema pode pedir autorização."
            }
            Self::Russian => {
                "Доверьтесь сертификату разработки LEAMP. Система может запросить авторизацию."
            }
            Self::Polish => {
                "Zaufaj certyfikatowi deweloperskiemu LEAMP. System może poprosić o autoryzację."
            }
            Self::Ukrainian => {
                "Довіртеся сертифікату розробки LEAMP. Система може попросити авторизацію."
            }
            Self::Turkish => {
                "LEAMP geliştirme sertifikasına güvenin. Sistem yetkilendirme isteyebilir."
            }
            Self::Greek => {
                "Εμπιστευτείτε το πιστοποιητικό ανάπτυξης του LEAMP. Το σύστημα μπορεί να ζητήσει εξουσιοδότηση."
            }
            Self::Hindi => "LEAMP विकास प्रमाणपत्र पर भरोसा करें। सिस्टम अनुमति माँग सकता है।",
            Self::Chinese => "信任 LEAMP 开发证书。系统可能会请求授权。",
            Self::Swedish => {
                "Lita på LEAMPs utvecklingscertifikat. Systemet kan begära behörighet."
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
                "The certificate files are incomplete or don't match. Remove them with `leamp ca repair` and install the certificate again."
            }
            Self::Italiano => {
                "I file del certificato sono incompleti o non corrispondono. Rimuovili con `leamp ca repair` e installa di nuovo il certificato."
            }
            Self::Shqip => {
                "Skedarët e certifikatës janë të paplotë ose nuk përputhen. Hiqi me `leamp ca repair` dhe instalo përsëri certifikatën."
            }
            Self::Spanish => {
                "Los archivos del certificado están incompletos o no coinciden. Elimínalos con `leamp ca repair` e instala el certificado de nuevo."
            }
            Self::French => {
                "Les fichiers du certificat sont incomplets ou ne correspondent pas. Supprimez-les avec `leamp ca repair` et réinstallez le certificat."
            }
            Self::Portuguese => {
                "Os arquivos do certificado estão incompletos ou não correspondem. Remova-os com `leamp ca repair` e instale o certificado novamente."
            }
            Self::Russian => {
                "Файлы сертификата неполные или не совпадают. Удалите их с помощью `leamp ca repair` и установите сертификат заново."
            }
            Self::Polish => {
                "Pliki certyfikatu są niekompletne lub nie pasują. Usuń je poleceniem `leamp ca repair` i zainstaluj certyfikat ponownie."
            }
            Self::Ukrainian => {
                "Файли сертифіката неповні або не збігаються. Видаліть їх за допомогою `leamp ca repair` і встановіть сертифікат знову."
            }
            Self::Turkish => {
                "Sertifika dosyaları eksik veya eşleşmiyor. `leamp ca repair` ile kaldırıp sertifikayı yeniden yükleyin."
            }
            Self::Greek => {
                "Τα αρχεία του πιστοποιητικού είναι ελλιπή ή δεν ταιριάζουν. Αφαιρέστε τα με `leamp ca repair` και εγκαταστήστε ξανά το πιστοποιητικό."
            }
            Self::Hindi => {
                "प्रमाणपत्र फ़ाइलें अधूरी हैं या मेल नहीं खातीं। उन्हें `leamp ca repair` से हटाएँ और प्रमाणपत्र फिर से इंस्टॉल करें।"
            }
            Self::Chinese => {
                "证书文件不完整或不匹配。请使用 `leamp ca repair` 删除它们，然后重新安装证书。"
            }
            Self::Swedish => {
                "Certifikatfilerna är ofullständiga eller matchar inte. Ta bort dem med `leamp ca repair` och installera certifikatet igen."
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

    pub fn folders_all(self) -> &'static str {
        match self {
            Self::English => "All projects",
            Self::Italiano => "Tutti i progetti",
            Self::Shqip => "Të gjitha projektet",
            Self::Spanish => "Todos los proyectos",
            Self::French => "Tous les projets",
            Self::Portuguese => "Todos os projetos",
            Self::Russian => "Все проекты",
            Self::Polish => "Wszystkie projekty",
            Self::Ukrainian => "Усі проєкти",
            Self::Turkish => "Tüm projeler",
            Self::Greek => "Όλα τα έργα",
            Self::Hindi => "सभी प्रोजेक्ट",
            Self::Chinese => "所有项目",
            Self::Swedish => "Alla projekt",
        }
    }

    pub fn folder_new(self) -> &'static str {
        match self {
            Self::English => "New folder",
            Self::Italiano => "Nuova cartella",
            Self::Shqip => "Dosje e re",
            Self::Spanish => "Nueva carpeta",
            Self::French => "Nouveau dossier",
            Self::Portuguese => "Nova pasta",
            Self::Russian => "Новая папка",
            Self::Polish => "Nowy folder",
            Self::Ukrainian => "Нова папка",
            Self::Turkish => "Yeni klasör",
            Self::Greek => "Νέος φάκελος",
            Self::Hindi => "नया फ़ोल्डर",
            Self::Chinese => "新建文件夹",
            Self::Swedish => "Ny mapp",
        }
    }

    pub fn folder_edit(self) -> &'static str {
        match self {
            Self::English => "Edit folder",
            Self::Italiano => "Modifica cartella",
            Self::Shqip => "Ndrysho dosjen",
            Self::Spanish => "Editar carpeta",
            Self::French => "Modifier le dossier",
            Self::Portuguese => "Editar pasta",
            Self::Russian => "Изменить папку",
            Self::Polish => "Edytuj folder",
            Self::Ukrainian => "Редагувати папку",
            Self::Turkish => "Klasörü düzenle",
            Self::Greek => "Επεξεργασία φακέλου",
            Self::Hindi => "फ़ोल्डर संपादित करें",
            Self::Chinese => "编辑文件夹",
            Self::Swedish => "Redigera mapp",
        }
    }

    pub fn folder_delete(self) -> &'static str {
        match self {
            Self::English => "Delete folder",
            Self::Italiano => "Elimina cartella",
            Self::Shqip => "Fshi dosjen",
            Self::Spanish => "Eliminar carpeta",
            Self::French => "Supprimer le dossier",
            Self::Portuguese => "Excluir pasta",
            Self::Russian => "Удалить папку",
            Self::Polish => "Usuń folder",
            Self::Ukrainian => "Видалити папку",
            Self::Turkish => "Klasörü sil",
            Self::Greek => "Διαγραφή φακέλου",
            Self::Hindi => "फ़ोल्डर हटाएँ",
            Self::Chinese => "删除文件夹",
            Self::Swedish => "Ta bort mapp",
        }
    }

    pub fn folder_create(self) -> &'static str {
        match self {
            Self::English => "Create folder",
            Self::Italiano => "Crea cartella",
            Self::Shqip => "Krijo dosje",
            Self::Spanish => "Crear carpeta",
            Self::French => "Créer le dossier",
            Self::Portuguese => "Criar pasta",
            Self::Russian => "Создать папку",
            Self::Polish => "Utwórz folder",
            Self::Ukrainian => "Створити папку",
            Self::Turkish => "Klasör oluştur",
            Self::Greek => "Δημιουργία φακέλου",
            Self::Hindi => "फ़ोल्डर बनाएँ",
            Self::Chinese => "创建文件夹",
            Self::Swedish => "Skapa mapp",
        }
    }

    pub fn folder_name(self) -> &'static str {
        match self {
            Self::English => "Folder name",
            Self::Italiano => "Nome cartella",
            Self::Shqip => "Emri i dosjes",
            Self::Spanish => "Nombre de la carpeta",
            Self::French => "Nom du dossier",
            Self::Portuguese => "Nome da pasta",
            Self::Russian => "Имя папки",
            Self::Polish => "Nazwa folderu",
            Self::Ukrainian => "Назва папки",
            Self::Turkish => "Klasör adı",
            Self::Greek => "Όνομα φακέλου",
            Self::Hindi => "फ़ोल्डर का नाम",
            Self::Chinese => "文件夹名称",
            Self::Swedish => "Mappnamn",
        }
    }

    pub fn folder_none(self) -> &'static str {
        match self {
            Self::English => "No folder",
            Self::Italiano => "Nessuna cartella",
            Self::Shqip => "Pa dosje",
            Self::Spanish => "Sin carpeta",
            Self::French => "Aucun dossier",
            Self::Portuguese => "Sem pasta",
            Self::Russian => "Без папки",
            Self::Polish => "Brak folderu",
            Self::Ukrainian => "Без папки",
            Self::Turkish => "Klasör yok",
            Self::Greek => "Χωρίς φάκελο",
            Self::Hindi => "कोई फ़ोल्डर नहीं",
            Self::Chinese => "无文件夹",
            Self::Swedish => "Ingen mapp",
        }
    }

    pub fn folder_move_to(self) -> &'static str {
        match self {
            Self::English => "Move to folder",
            Self::Italiano => "Sposta in cartella",
            Self::Shqip => "Zhvendos në dosje",
            Self::Spanish => "Mover a carpeta",
            Self::French => "Déplacer vers le dossier",
            Self::Portuguese => "Mover para pasta",
            Self::Russian => "Переместить в папку",
            Self::Polish => "Przenieś do folderu",
            Self::Ukrainian => "Перемістити в папку",
            Self::Turkish => "Klasöre taşı",
            Self::Greek => "Μετακίνηση σε φάκελο",
            Self::Hindi => "फ़ोल्डर में ले जाएँ",
            Self::Chinese => "移动到文件夹",
            Self::Swedish => "Flytta till mapp",
        }
    }

    pub fn folder_empty(self) -> &'static str {
        match self {
            Self::English => "No projects in this folder.",
            Self::Italiano => "Nessun progetto in questa cartella.",
            Self::Shqip => "Nuk ka projekte në këtë dosje.",
            Self::Spanish => "No hay proyectos en esta carpeta.",
            Self::French => "Aucun projet dans ce dossier.",
            Self::Portuguese => "Não há projetos nesta pasta.",
            Self::Russian => "В этой папке нет проектов.",
            Self::Polish => "Brak projektów w tym folderze.",
            Self::Ukrainian => "У цій папці немає проєктів.",
            Self::Turkish => "Bu klasörde proje yok.",
            Self::Greek => "Δεν υπάρχουν έργα σε αυτόν τον φάκελο.",
            Self::Hindi => "इस फ़ोल्डर में कोई प्रोजेक्ट नहीं है।",
            Self::Chinese => "此文件夹中没有项目。",
            Self::Swedish => "Inga projekt i den här mappen.",
        }
    }

    pub fn folder_delete_body(self, name: &str) -> String {
        match self {
            Self::English => format!(
                "Delete the folder \"{name}\"? Projects stay in LEAMP and become ungrouped."
            ),
            Self::Italiano => format!(
                "Eliminare la cartella \"{name}\"? I progetti restano in LEAMP e non saranno più raggruppati."
            ),
            Self::Shqip => format!(
                "Të fshihet dosja \"{name}\"? Projektet mbeten në LEAMP dhe nuk grupohen më."
            ),
            Self::Spanish => format!(
                "¿Eliminar la carpeta \"{name}\"? Los proyectos permanecen en LEAMP y quedan sin grupo."
            ),
            Self::French => format!(
                "Supprimer le dossier « {name} » ? Les projets restent dans LEAMP et ne sont plus regroupés."
            ),
            Self::Portuguese => format!(
                "Excluir a pasta \"{name}\"? Os projetos permanecem no LEAMP e ficam sem pasta."
            ),
            Self::Russian => {
                format!("Удалить папку «{name}»? Проекты останутся в LEAMP и станут без папки.")
            }
            Self::Polish => {
                format!("Usunąć folder „{name}”? Projekty pozostaną w LEAMP i nie będą zgrupowane.")
            }
            Self::Ukrainian => {
                format!("Видалити папку «{name}»? Проєкти залишаться в LEAMP і стануть без папки.")
            }
            Self::Turkish => {
                format!("\"{name}\" klasörü silinsin mi? Projeler LEAMP'te kalır ve gruplanmaz.")
            }
            Self::Greek => {
                format!("Διαγραφή του φακέλου «{name}»; Τα έργα παραμένουν στο LEAMP χωρίς ομάδα.")
            }
            Self::Hindi => {
                format!("फ़ोल्डर \"{name}\" हटाएँ? प्रोजेक्ट LEAMP में रहेंगे और समूह से बाहर हो जाएँगे।")
            }
            Self::Chinese => format!("删除文件夹“{name}”？项目仍保留在 LEAMP 中，但不再分组。"),
            Self::Swedish => format!(
                "Ta bort mappen \"{name}\"? Projekten stannar i LEAMP och blir ogrupperade."
            ),
        }
    }

    pub fn folder_name_required(self) -> &'static str {
        match self {
            Self::English => "Enter a folder name.",
            Self::Italiano => "Inserisci un nome per la cartella.",
            Self::Shqip => "Vendos një emër për dosjen.",
            Self::Spanish => "Introduce un nombre para la carpeta.",
            Self::French => "Saisissez un nom pour le dossier.",
            Self::Portuguese => "Informe um nome para a pasta.",
            Self::Russian => "Введите имя папки.",
            Self::Polish => "Wpisz nazwę folderu.",
            Self::Ukrainian => "Введіть назву папки.",
            Self::Turkish => "Bir klasör adı girin.",
            Self::Greek => "Εισαγάγετε όνομα φακέλου.",
            Self::Hindi => "फ़ोल्डर का नाम दर्ज करें।",
            Self::Chinese => "请输入文件夹名称。",
            Self::Swedish => "Ange ett mappnamn.",
        }
    }

    pub fn folder_name_exists(self) -> &'static str {
        match self {
            Self::English => "A folder with this name already exists.",
            Self::Italiano => "Esiste già una cartella con questo nome.",
            Self::Shqip => "Një dosje me këtë emër ekziston tashmë.",
            Self::Spanish => "Ya existe una carpeta con este nombre.",
            Self::French => "Un dossier portant ce nom existe déjà.",
            Self::Portuguese => "Já existe uma pasta com este nome.",
            Self::Russian => "Папка с таким именем уже существует.",
            Self::Polish => "Folder o tej nazwie już istnieje.",
            Self::Ukrainian => "Папка з такою назвою вже існує.",
            Self::Turkish => "Bu adla bir klasör zaten var.",
            Self::Greek => "Υπάρχει ήδη φάκελος με αυτό το όνομα.",
            Self::Hindi => "इस नाम का फ़ोल्डर पहले से मौजूद है।",
            Self::Chinese => "已存在同名文件夹。",
            Self::Swedish => "Det finns redan en mapp med det här namnet.",
        }
    }

    pub fn folder_projects(self) -> &'static str {
        match self {
            Self::English => "Projects in this folder",
            Self::Italiano => "Progetti in questa cartella",
            Self::Shqip => "Projektet në këtë dosje",
            Self::Spanish => "Proyectos en esta carpeta",
            Self::French => "Projets dans ce dossier",
            Self::Portuguese => "Projetos nesta pasta",
            Self::Russian => "Проекты в этой папке",
            Self::Polish => "Projekty w tym folderze",
            Self::Ukrainian => "Проєкти в цій папці",
            Self::Turkish => "Bu klasördeki projeler",
            Self::Greek => "Έργα σε αυτόν τον φάκελο",
            Self::Hindi => "इस फ़ोल्डर के प्रोजेक्ट",
            Self::Chinese => "此文件夹中的项目",
            Self::Swedish => "Projekt i den här mappen",
        }
    }

    pub fn folder_projects_hint(self) -> &'static str {
        match self {
            Self::English => {
                "A project can belong to one folder. Checking it here moves it from another folder."
            }
            Self::Italiano => {
                "Un progetto può stare in una sola cartella. Se lo selezioni qui, viene spostato da un'altra cartella."
            }
            Self::Shqip => {
                "Një projekt mund t'i përkasë vetëm një dosjeje. Duke e zgjedhur këtu, zhvendoset nga një dosje tjetër."
            }
            Self::Spanish => {
                "Un proyecto solo puede pertenecer a una carpeta. Si lo marcas aquí, se mueve desde otra carpeta."
            }
            Self::French => {
                "Un projet ne peut appartenir qu’à un seul dossier. Le cocher ici le déplace depuis un autre dossier."
            }
            Self::Portuguese => {
                "Um projeto só pode pertencer a uma pasta. Ao selecioná-lo aqui, é movido de outra pasta."
            }
            Self::Russian => {
                "Проект может входить только в одну папку. Если отметить его здесь, он будет перемещён из другой папки."
            }
            Self::Polish => {
                "Projekt może należeć tylko do jednego folderu. Zaznaczenie go tutaj przenosi go z innego folderu."
            }
            Self::Ukrainian => {
                "Проєкт може належати лише до однієї папки. Якщо позначити його тут, його буде переміщено з іншої папки."
            }
            Self::Turkish => {
                "Bir proje yalnızca bir klasöre ait olabilir. Buradan seçmek onu başka bir klasörden taşır."
            }
            Self::Greek => {
                "Ένα έργο μπορεί να ανήκει σε έναν μόνο φάκελο. Αν το επιλέξετε εδώ, μετακινείται από άλλον φάκελο."
            }
            Self::Hindi => {
                "एक प्रोजेक्ट केवल एक फ़ोल्डर में हो सकता है। यहाँ चुनने पर इसे दूसरे फ़ोल्डर से ले जाया जाएगा।"
            }
            Self::Chinese => "一个项目只能属于一个文件夹。在此勾选会将其从另一个文件夹移过来。",
            Self::Swedish => {
                "Ett projekt kan bara tillhöra en mapp. Om du markerar det här flyttas det från en annan mapp."
            }
        }
    }

    pub fn folder_name_invalid(self) -> &'static str {
        match self {
            Self::English => {
                "Use a name without slashes or control characters, up to 64 characters."
            }
            Self::Italiano => {
                "Usa un nome senza barre né caratteri di controllo, fino a 64 caratteri."
            }
            Self::Shqip => {
                "Përdor një emër pa pjerrësi ose karaktere kontrolli, deri në 64 karaktere."
            }
            Self::Spanish => {
                "Usa un nombre sin barras ni caracteres de control, de hasta 64 caracteres."
            }
            Self::French => {
                "Utilisez un nom sans barres obliques ni caractères de contrôle, jusqu’à 64 caractères."
            }
            Self::Portuguese => {
                "Use um nome sem barras nem caracteres de controlo, com até 64 caracteres."
            }
            Self::Russian => {
                "Используйте имя без косых черт и управляющих символов, до 64 символов."
            }
            Self::Polish => "Użyj nazwy bez ukośników i znaków sterujących, do 64 znaków.",
            Self::Ukrainian => {
                "Використайте назву без скісних рисок і керівних символів, до 64 символів."
            }
            Self::Turkish => {
                "Eğik çizgi veya denetim karakteri olmayan, en fazla 64 karakterlik bir ad kullanın."
            }
            Self::Greek => {
                "Χρησιμοποιήστε όνομα χωρίς κάθετες ή χαρακτήρες ελέγχου, έως 64 χαρακτήρες."
            }
            Self::Hindi => "स्लैश या नियंत्रण वर्णों के बिना, 64 वर्णों तक का नाम उपयोग करें।",
            Self::Chinese => "请使用不含斜杠或控制字符、最多 64 个字符的名称。",
            Self::Swedish => "Använd ett namn utan snedstreck eller styrtecken, högst 64 tecken.",
        }
    }

    pub fn folders_load_failed(self) -> &'static str {
        match self {
            Self::English => "Could not load project folders.",
            Self::Italiano => "Impossibile caricare le cartelle dei progetti.",
            Self::Shqip => "Nuk u ngarkuan dot dosjet e projekteve.",
            Self::Spanish => "No se pudieron cargar las carpetas de proyectos.",
            Self::French => "Impossible de charger les dossiers de projets.",
            Self::Portuguese => "Não foi possível carregar as pastas de projetos.",
            Self::Russian => "Не удалось загрузить папки проектов.",
            Self::Polish => "Nie udało się wczytać folderów projektów.",
            Self::Ukrainian => "Не вдалося завантажити папки проєктів.",
            Self::Turkish => "Proje klasörleri yüklenemedi.",
            Self::Greek => "Δεν ήταν δυνατή η φόρτωση των φακέλων έργων.",
            Self::Hindi => "प्रोजेक्ट फ़ोल्डर लोड नहीं हो सके।",
            Self::Chinese => "无法加载项目文件夹。",
            Self::Swedish => "Det gick inte att läsa in projektmappar.",
        }
    }

    pub fn notice_folder_created(self) -> &'static str {
        match self {
            Self::English => "Folder created",
            Self::Italiano => "Cartella creata",
            Self::Shqip => "Dosja u krijua",
            Self::Spanish => "Carpeta creada",
            Self::French => "Dossier créé",
            Self::Portuguese => "Pasta criada",
            Self::Russian => "Папка создана",
            Self::Polish => "Folder utworzony",
            Self::Ukrainian => "Папку створено",
            Self::Turkish => "Klasör oluşturuldu",
            Self::Greek => "Ο φάκελος δημιουργήθηκε",
            Self::Hindi => "फ़ोल्डर बनाया गया",
            Self::Chinese => "文件夹已创建",
            Self::Swedish => "Mappen skapad",
        }
    }

    pub fn notice_folder_updated(self) -> &'static str {
        match self {
            Self::English => "Folder updated",
            Self::Italiano => "Cartella aggiornata",
            Self::Shqip => "Dosja u përditësua",
            Self::Spanish => "Carpeta actualizada",
            Self::French => "Dossier mis à jour",
            Self::Portuguese => "Pasta atualizada",
            Self::Russian => "Папка обновлена",
            Self::Polish => "Folder zaktualizowany",
            Self::Ukrainian => "Папку оновлено",
            Self::Turkish => "Klasör güncellendi",
            Self::Greek => "Ο φάκελος ενημερώθηκε",
            Self::Hindi => "फ़ोल्डर अपडेट हुआ",
            Self::Chinese => "文件夹已更新",
            Self::Swedish => "Mappen uppdaterad",
        }
    }

    pub fn notice_folder_deleted(self) -> &'static str {
        match self {
            Self::English => "Folder deleted",
            Self::Italiano => "Cartella eliminata",
            Self::Shqip => "Dosja u fshi",
            Self::Spanish => "Carpeta eliminada",
            Self::French => "Dossier supprimé",
            Self::Portuguese => "Pasta excluída",
            Self::Russian => "Папка удалена",
            Self::Polish => "Folder usunięty",
            Self::Ukrainian => "Папку видалено",
            Self::Turkish => "Klasör silindi",
            Self::Greek => "Ο φάκελος διαγράφηκε",
            Self::Hindi => "फ़ोल्डर हटाया गया",
            Self::Chinese => "文件夹已删除",
            Self::Swedish => "Mappen borttagen",
        }
    }

    pub fn notice_folder_assigned(self) -> &'static str {
        match self {
            Self::English => "Project folder updated",
            Self::Italiano => "Cartella del progetto aggiornata",
            Self::Shqip => "Dosja e projektit u përditësua",
            Self::Spanish => "Carpeta del proyecto actualizada",
            Self::French => "Dossier du projet mis à jour",
            Self::Portuguese => "Pasta do projeto atualizada",
            Self::Russian => "Папка проекта обновлена",
            Self::Polish => "Folder projektu zaktualizowany",
            Self::Ukrainian => "Папку проєкту оновлено",
            Self::Turkish => "Proje klasörü güncellendi",
            Self::Greek => "Ο φάκελος του έργου ενημερώθηκε",
            Self::Hindi => "प्रोजेक्ट फ़ोल्डर अपडेट हुआ",
            Self::Chinese => "项目文件夹已更新",
            Self::Swedish => "Projektmappen uppdaterad",
        }
    }

    pub fn stopped_title(self) -> &'static str {
        match self {
            Self::English => copy::LEAMP_STOPPED,
            Self::Italiano => "LEAMP è fermo",
            Self::Shqip => "LEAMP është i ndaluar",
            Self::Spanish => "LEAMP está detenido",
            Self::French => "LEAMP est arrêté",
            Self::Portuguese => "O LEAMP está parado",
            Self::Russian => "LEAMP остановлен",
            Self::Polish => "LEAMP jest zatrzymany",
            Self::Ukrainian => "LEAMP зупинено",
            Self::Turkish => "LEAMP durduruldu",
            Self::Greek => "Το LEAMP είναι σταματημένο",
            Self::Hindi => "LEAMP बंद है",
            Self::Chinese => "LEAMP 已停止",
            Self::Swedish => "LEAMP är stoppat",
        }
    }

    pub fn stopped_body(self) -> &'static str {
        match self {
            Self::English => "Start LEAMP to manage projects, or refresh to check again.",
            Self::Italiano => {
                "Connettiti a LEAMP per gestire i progetti. Avvialo o aggiorna lo stato."
            }
            Self::Shqip => "Lidhu me LEAMP për të menaxhuar projektet. Nise ose rifresko statusin.",
            Self::Spanish => {
                "Conéctate a LEAMP para gestionar los proyectos. Inícialo o actualiza el estado."
            }
            Self::French => {
                "Connectez-vous à LEAMP pour gérer les projets. Démarrez-le ou actualisez l'état."
            }
            Self::Portuguese => {
                "Ligue-se ao LEAMP para gerir os projetos. Inicie-o ou atualize o estado."
            }
            Self::Russian => {
                "Подключитесь к LEAMP для управления проектами. Запустите его или обновите состояние."
            }
            Self::Polish => {
                "Połącz się z LEAMP, aby zarządzać projektami. Uruchom go lub odśwież stan."
            }
            Self::Ukrainian => {
                "Під'єднайтеся до LEAMP, щоб керувати проєктами. Запустіть його або оновіть стан."
            }
            Self::Turkish => {
                "Projeleri yönetmek için LEAMP'e bağlanın. Başlatın veya durumu yenileyin."
            }
            Self::Greek => {
                "Συνδεθείτε στο LEAMP για να διαχειριστείτε τα έργα. Εκκινήστε το ή ανανεώστε την κατάσταση."
            }
            Self::Hindi => "प्रोजेक्ट प्रबंधित करने के लिए LEAMP से जुड़ें। इसे शुरू करें या स्थिति रीफ़्रेश करें।",
            Self::Chinese => "连接 LEAMP 以管理项目。启动它或刷新状态。",
            Self::Swedish => {
                "Anslut till LEAMP för att hantera projekt. Starta det eller uppdatera statusen."
            }
        }
    }

    pub fn stopped_add_body(self) -> &'static str {
        match self {
            Self::English => "Adding a project starts LEAMP.",
            Self::Italiano => "LEAMP si avvia automaticamente quando crei il progetto.",
            Self::Shqip => "LEAMP niset automatikisht kur krijon projektin.",
            Self::Spanish => "LEAMP se inicia automáticamente al crear el proyecto.",
            Self::French => "LEAMP démarre automatiquement lorsque vous créez le projet.",
            Self::Portuguese => "O LEAMP inicia automaticamente quando cria o projeto.",
            Self::Russian => "LEAMP запускается автоматически при создании проекта.",
            Self::Polish => "LEAMP uruchamia się automatycznie po utworzeniu projektu.",
            Self::Ukrainian => "LEAMP запускається автоматично під час створення проєкту.",
            Self::Turkish => "LEAMP, projeyi oluşturduğunuzda otomatik olarak başlar.",
            Self::Greek => "Το LEAMP ξεκινά αυτόματα όταν δημιουργείτε το έργο.",
            Self::Hindi => "प्रोजेक्ट बनाते ही LEAMP अपने आप शुरू हो जाता है।",
            Self::Chinese => "创建项目时 LEAMP 会自动启动。",
            Self::Swedish => "LEAMP startar automatiskt när du skapar projektet.",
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
            Self::English => "Add a project to start LEAMP.",
            Self::Italiano => "Aggiungi il primo progetto: LEAMP si avvia automaticamente.",
            Self::Shqip => "Shto projektin e parë; LEAMP niset automatikisht.",
            Self::Spanish => "Añade el primer proyecto; LEAMP se inicia automáticamente.",
            Self::French => "Ajoutez le premier projet ; LEAMP démarre automatiquement.",
            Self::Portuguese => "Adicione o primeiro projeto; o LEAMP inicia automaticamente.",
            Self::Russian => "Добавьте первый проект — LEAMP запустится автоматически.",
            Self::Polish => "Dodaj pierwszy projekt — LEAMP uruchomi się automatycznie.",
            Self::Ukrainian => "Додайте перший проєкт — LEAMP запуститься автоматично.",
            Self::Turkish => "İlk projeyi ekleyin; LEAMP otomatik olarak başlar.",
            Self::Greek => "Προσθέστε το πρώτο έργο· το LEAMP ξεκινά αυτόματα.",
            Self::Hindi => "पहला प्रोजेक्ट जोड़ें; LEAMP अपने आप शुरू हो जाता है।",
            Self::Chinese => "添加第一个项目，LEAMP 会自动启动。",
            Self::Swedish => "Lägg till det första projektet; LEAMP startar automatiskt.",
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

    pub fn badge_unknown(self) -> &'static str {
        match self {
            Self::English => "Unverified",
            Self::Italiano => "Non verificato",
            Self::Shqip => "I paverifikuar",
            Self::Spanish => "Sin verificar",
            Self::French => "Non vérifié",
            Self::Portuguese => "Não verificado",
            Self::Russian => "Не проверено",
            Self::Polish => "Niezweryfikowany",
            Self::Ukrainian => "Не перевірено",
            Self::Turkish => "Doğrulanmadı",
            Self::Greek => "Μη επαληθευμένο",
            Self::Hindi => "असत्यापित",
            Self::Chinese => "未验证",
            Self::Swedish => "Overifierad",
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
            Self::English => "Quit and stop LEAMP",
            Self::Italiano => "Esci e ferma LEAMP",
            Self::Shqip => "Dil dhe ndalo LEAMP",
            Self::Spanish => "Salir y detener LEAMP",
            Self::French => "Quitter et arrêter LEAMP",
            Self::Portuguese => "Sair e parar o LEAMP",
            Self::Russian => "Выйти и остановить LEAMP",
            Self::Polish => "Zakończ i zatrzymaj LEAMP",
            Self::Ukrainian => "Вийти й зупинити LEAMP",
            Self::Turkish => "Çık ve LEAMP'i durdur",
            Self::Greek => "Έξοδος και διακοπή LEAMP",
            Self::Hindi => "बाहर निकलें और LEAMP बंद करें",
            Self::Chinese => "退出并停止 LEAMP",
            Self::Swedish => "Avsluta och stoppa LEAMP",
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
                "La cartella resta di tua proprietà e non verrà mai eliminata da LEAMP."
            }
            Self::Shqip => "Dosja mbetet e jotja; LEAMP nuk e fshin kurrë.",
            Self::Spanish => "La carpeta sigue siendo tuya; LEAMP nunca la elimina.",
            Self::French => "Le dossier reste le vôtre ; LEAMP ne le supprime jamais.",
            Self::Portuguese => "A pasta continua a ser sua; o LEAMP nunca a elimina.",
            Self::Russian => "Папка остаётся вашей; LEAMP никогда её не удаляет.",
            Self::Polish => "Folder pozostaje twój; LEAMP nigdy go nie usuwa.",
            Self::Ukrainian => "Тека залишається вашою; LEAMP ніколи її не видаляє.",
            Self::Turkish => "Klasör sizin kalır; LEAMP onu asla silmez.",
            Self::Greek => "Ο φάκελος παραμένει δικός σας· το LEAMP δεν τον διαγράφει ποτέ.",
            Self::Hindi => "फ़ोल्डर आपका ही रहता है; LEAMP उसे कभी नहीं हटाता।",
            Self::Chinese => "文件夹始终归你所有；LEAMP 绝不会删除它。",
            Self::Swedish => "Mappen förblir din; LEAMP raderar den aldrig.",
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

    pub fn host_example(self) -> &'static str {
        match self {
            Self::English => "Example: site.dev",
            Self::Italiano => "Esempio: site.dev",
            Self::Shqip => "Shembull: site.dev",
            Self::Spanish => "Ejemplo: site.dev",
            Self::French => "Exemple : site.dev",
            Self::Portuguese => "Exemplo: site.dev",
            Self::Russian => "Пример: site.dev",
            Self::Polish => "Przykład: site.dev",
            Self::Ukrainian => "Приклад: site.dev",
            Self::Turkish => "Örnek: site.dev",
            Self::Greek => "Παράδειγμα: site.dev",
            Self::Hindi => "उदाहरण: site.dev",
            Self::Chinese => "示例：site.dev",
            Self::Swedish => "Exempel: site.dev",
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
            Self::English => "Start when LEAMP starts",
            Self::Italiano => "Avvia al prossimo avvio di LEAMP",
            Self::Shqip => "Nise në nisjen tjetër të LEAMP",
            Self::Spanish => "Iniciar en el próximo arranque de LEAMP",
            Self::French => "Démarrer au prochain lancement de LEAMP",
            Self::Portuguese => "Iniciar no próximo arranque do LEAMP",
            Self::Russian => "Запускать при следующем старте LEAMP",
            Self::Polish => "Uruchom przy następnym starcie LEAMP",
            Self::Ukrainian => "Запускати при наступному старті LEAMP",
            Self::Turkish => "Sonraki LEAMP başlatmasında başlat",
            Self::Greek => "Εκκίνηση στην επόμενη εκκίνηση του LEAMP",
            Self::Hindi => "अगली LEAMP शुरुआत पर चालू करें",
            Self::Chinese => "下次启动 LEAMP 时自动运行",
            Self::Swedish => "Starta vid nästa LEAMP-start",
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
                    "Eliminare {name} da LEAMP? Se è attivo, viene prima fermato. La cartella sorgente e i dati del database restano. Il dominio locale e la configurazione del progetto vengono rimossi."
                )
            }
            Self::Shqip => {
                format!(
                    "Të fshihet {name} nga LEAMP? Nëse është aktiv, ndalohet fillimisht. Dosja burimore dhe të dhënat e bazës ruhen. Domain-i lokal dhe konfigurimi i projektit hiqen."
                )
            }
            Self::Spanish => {
                format!(
                    "¿Eliminar {name} de LEAMP? Si está activo, se detiene primero. La carpeta de origen y los datos de la base de datos se conservan. El dominio local y la configuración del proyecto se eliminan."
                )
            }
            Self::French => {
                format!(
                    "Supprimer {name} de LEAMP ? S'il est actif, il est d'abord arrêté. Le dossier source et les données de la base sont conservés. Le domaine local et la configuration du projet sont supprimés."
                )
            }
            Self::Portuguese => {
                format!(
                    "Excluir {name} do LEAMP? Se estiver ativo, ele é parado primeiro. A pasta de origem e os dados da base de dados são mantidos. O domínio local e a configuração do projeto são removidos."
                )
            }
            Self::Russian => {
                format!(
                    "Удалить {name} из LEAMP? Если проект запущен, он сначала будет остановлен. Папка с исходниками и данные базы сохранятся. Локальный домен и конфигурация проекта будут удалены."
                )
            }
            Self::Polish => {
                format!(
                    "Usunąć {name} z LEAMP? Jeśli projekt jest uruchomiony, zostanie najpierw zatrzymany. Folder źródłowy i dane bazy danych zostaną zachowane. Domena lokalna i konfiguracja projektu zostaną usunięte."
                )
            }
            Self::Ukrainian => {
                format!(
                    "Видалити {name} з LEAMP? Якщо проєкт запущено, його буде спочатку зупинено. Тека з вихідним кодом і дані бази залишаться. Локальний домен і конфігурацію проєкту буде видалено."
                )
            }
            Self::Turkish => {
                format!(
                    "{name} projesi LEAMP'den silinsin mi? Proje çalışıyorsa önce durdurulur. Kaynak klasör ve veritabanı verileri korunur. Yerel alan adı ve proje yapılandırması silinir."
                )
            }
            Self::Greek => {
                format!(
                    "Να διαγραφεί το {name} από το LEAMP; Αν είναι ενεργό, σταματά πρώτα. Ο φάκελος πηγαίου κώδικα και τα δεδομένα της βάσης διατηρούνται. Ο τοπικός τομέας και η ρύθμιση του έργου διαγράφονται."
                )
            }
            Self::Hindi => {
                format!(
                    "{name} को LEAMP से हटाएँ? यदि यह चल रहा है, तो पहले बंद किया जाएगा। स्रोत फ़ोल्डर और डेटाबेस डेटा सुरक्षित रहते हैं। स्थानीय डोमेन और प्रोजेक्ट कॉन्फ़िगरेशन हट जाते हैं।"
                )
            }
            Self::Chinese => {
                format!(
                    "从 LEAMP 中删除 {name}？如果项目正在运行，会先停止。源文件夹和数据库数据会保留，本地域名和项目配置将被删除。"
                )
            }
            Self::Swedish => {
                format!(
                    "Ta bort {name} från LEAMP? Om projektet är aktivt stoppas det först. Källkodsmappen och databasens data behålls. Den lokala domänen och projektkonfigurationen tas bort."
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
            Self::English => "LEAMP did not become ready. Check its log and try Start again.",
            Self::Italiano => "LEAMP non è pronto. Controlla il log e riprova ad avviarlo.",
            Self::Shqip => "LEAMP nuk është gati. Kontrollo regjistrin dhe provo sërish Nis.",
            Self::Spanish => {
                "LEAMP no está listo. Revisa el registro e intenta iniciarlo de nuevo."
            }
            Self::Portuguese => {
                "O LEAMP não está pronto. Verifica o registo e tenta iniciar novamente."
            }
            Self::French => {
                "LEAMP n’est pas prêt. Consultez le journal et réessayez de le démarrer."
            }
            Self::Russian => "LEAMP не готов. Проверьте журнал и попробуйте запустить снова.",
            Self::Polish => "LEAMP nie jest gotowy. Sprawdź dziennik i spróbuj uruchomić ponownie.",
            Self::Ukrainian => "LEAMP не готовий. Перевірте журнал і спробуйте запустити знову.",
            Self::Turkish => "LEAMP hazır değil. Günlüğü kontrol edip yeniden başlatmayı deneyin.",
            Self::Greek => {
                "Το LEAMP δεν είναι έτοιμο. Ελέγξτε το αρχείο καταγραφής και δοκιμάστε ξανά."
            }
            Self::Hindi => "LEAMP तैयार नहीं है। लॉग देखें और फिर से शुरू करें।",
            Self::Chinese => "LEAMP 尚未就绪。请检查日志并尝试重新启动。",
            Self::Swedish => "LEAMP är inte redo. Kontrollera loggen och försök starta igen.",
        }
    }

    pub fn notice_started(self) -> &'static str {
        match self {
            Self::English => copy::LEAMP_STARTED,
            Self::Italiano => "LEAMP è stato avviato",
            Self::Shqip => "LEAMP u nis",
            Self::Spanish | Self::Portuguese => "LEAMP iniciado",
            Self::French => "LEAMP démarré",
            Self::Russian => "LEAMP запущен",
            Self::Polish => "LEAMP uruchomiony",
            Self::Ukrainian => "LEAMP запущено",
            Self::Turkish => "LEAMP başlatıldı",
            Self::Greek => "Το LEAMP ξεκίνησε",
            Self::Hindi => "LEAMP शुरू हो गया",
            Self::Chinese => "LEAMP 已启动",
            Self::Swedish => "LEAMP startat",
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
            Self::Italiano => format!("Risposta inattesa da LEAMP: {detail}"),
            Self::Shqip => format!("Përgjigje e papritur nga LEAMP: {detail}"),
            Self::Spanish => format!("Respuesta inesperada de LEAMP: {detail}"),
            Self::French => format!("Réponse inattendue de LEAMP : {detail}"),
            Self::Portuguese => format!("Resposta inesperada do LEAMP: {detail}"),
            Self::Russian => format!("Неожиданный ответ LEAMP: {detail}"),
            Self::Polish => format!("Nieoczekiwana odpowiedź LEAMP: {detail}"),
            Self::Ukrainian => format!("Неочікувана відповідь LEAMP: {detail}"),
            Self::Turkish => format!("LEAMP'den beklenmeyen yanıt: {detail}"),
            Self::Greek => format!("Απροσδόκητη απάντηση από το LEAMP: {detail}"),
            Self::Hindi => format!("LEAMP से अप्रत्याशित प्रतिक्रिया: {detail}"),
            Self::Chinese => format!("LEAMP 返回了意外响应：{detail}"),
            Self::Swedish => format!("Oväntat svar från LEAMP: {detail}"),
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
            Self::English => "LEAMP unavailable",
            Self::Italiano => "LEAMP non disponibile",
            Self::Shqip => "LEAMP i padisponueshëm",
            Self::Spanish => "LEAMP no disponible",
            Self::French => "LEAMP indisponible",
            Self::Portuguese => "LEAMP indisponível",
            Self::Russian => "LEAMP недоступен",
            Self::Polish => "LEAMP niedostępny",
            Self::Ukrainian => "LEAMP недоступний",
            Self::Turkish => "LEAMP kullanılamıyor",
            Self::Greek => "Το LEAMP δεν είναι διαθέσιμο",
            Self::Hindi => "LEAMP उपलब्ध नहीं",
            Self::Chinese => "LEAMP 不可用",
            Self::Swedish => "LEAMP inte tillgängligt",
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
                "Aggiorna i dati dei progetti, sincronizza i domini locali o ripara la configurazione di LEAMP."
            }
            Self::Shqip => {
                "Rifresko të dhënat e projekteve, sinkronizo domenët lokale ose riparo konfigurimin e LEAMP."
            }
            Self::Spanish => {
                "Actualiza los datos de los proyectos, sincroniza los dominios locales o repara la configuración de LEAMP."
            }
            Self::French => {
                "Actualisez les données des projets, synchronisez les domaines locaux ou réparez la configuration de LEAMP."
            }
            Self::Portuguese => {
                "Atualize os dados dos projetos, sincronize os domínios locais ou repare a configuração do LEAMP."
            }
            Self::Russian => {
                "Обновите данные проектов, синхронизируйте локальные домены или восстановите настройку LEAMP."
            }
            Self::Polish => {
                "Odśwież dane projektów, zsynchronizuj domeny lokalne lub napraw konfigurację LEAMP."
            }
            Self::Ukrainian => {
                "Оновіть дані проєктів, синхронізуйте локальні домени або відновіть налаштування LEAMP."
            }
            Self::Turkish => {
                "Proje verilerini yenileyin, yerel alan adlarını eşitleyin veya LEAMP kurulumunu onarın."
            }
            Self::Greek => {
                "Ανανεώστε τα δεδομένα των έργων, συγχρονίστε τους τοπικούς τομείς ή επιδιορθώστε τη ρύθμιση του LEAMP."
            }
            Self::Hindi => "प्रोजेक्ट डेटा रीफ़्रेश करें, स्थानीय डोमेन सिंक करें या LEAMP सेटअप ठीक करें।",
            Self::Chinese => "刷新项目数据、同步本地域名或修复 LEAMP 设置。",
            Self::Swedish => {
                "Uppdatera projektdata, synkronisera lokala domäner eller reparera LEAMP-konfigurationen."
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
            Self::English => "MCP server not found. Reinstall LEAMP or add leamp-mcp to PATH.",
            Self::Italiano => {
                "Il binario leamp-mcp non è stato trovato. Installa il pacchetto LEAMP o aggiungilo al PATH."
            }
            Self::Shqip => "Binari leamp-mcp nuk u gjet. Instalo paketën LEAMP ose shtoje në PATH.",
            Self::Spanish => {
                "No se encontró el binario leamp-mcp. Instala el paquete LEAMP o añádelo al PATH."
            }
            Self::French => {
                "Le binaire leamp-mcp est introuvable. Installez le paquet LEAMP ou ajoutez-le au PATH."
            }
            Self::Portuguese => {
                "O binário leamp-mcp não foi encontrado. Instale o pacote LEAMP ou adicione-o ao PATH."
            }
            Self::Russian => {
                "Двоичный файл leamp-mcp не найден. Установите пакет LEAMP или добавьте его в PATH."
            }
            Self::Polish => {
                "Nie znaleziono pliku leamp-mcp. Zainstaluj pakiet LEAMP lub dodaj go do PATH."
            }
            Self::Ukrainian => {
                "Двійковий файл leamp-mcp не знайдено. Встановіть пакет LEAMP або додайте його до PATH."
            }
            Self::Turkish => {
                "leamp-mcp ikili dosyası bulunamadı. LEAMP paketini kurun veya PATH'e ekleyin."
            }
            Self::Greek => {
                "Το εκτελέσιμο leamp-mcp δεν βρέθηκε. Εγκαταστήστε το πακέτο LEAMP ή προσθέστε το στο PATH."
            }
            Self::Hindi => "leamp-mcp बाइनरी नहीं मिली। LEAMP पैकेज इंस्टॉल करें या इसे PATH में जोड़ें।",
            Self::Chinese => "未找到 leamp-mcp 可执行文件。请安装 LEAMP 软件包或将其加入 PATH。",
            Self::Swedish => {
                "Binärfilen leamp-mcp hittades inte. Installera LEAMP-paketet eller lägg till den i PATH."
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
            Self::English => "Edit config.toml, then restart LEAMP to apply changes.",
            Self::Italiano => {
                "Letto da config.toml. Modifica il file e riavvia LEAMP per applicare le modifiche."
            }
            Self::Shqip => {
                "Lexohet nga config.toml. Ndrysho skedarin dhe rinis LEAMP për t'i aplikuar ndryshimet."
            }
            Self::Spanish => {
                "Se lee de config.toml. Edita el archivo y reinicia LEAMP para aplicar los cambios."
            }
            Self::French => {
                "Lu depuis config.toml. Modifiez le fichier et redémarrez LEAMP pour appliquer les changements."
            }
            Self::Portuguese => {
                "Lido de config.toml. Edite o ficheiro e reinicie o LEAMP para aplicar as alterações."
            }
            Self::Russian => {
                "Читается из config.toml. Измените файл и перезапустите LEAMP, чтобы применить изменения."
            }
            Self::Polish => {
                "Odczytywane z config.toml. Edytuj plik i uruchom ponownie LEAMP, aby zastosować zmiany."
            }
            Self::Ukrainian => {
                "Читається з config.toml. Змініть файл і перезапустіть LEAMP, щоб застосувати зміни."
            }
            Self::Turkish => {
                "config.toml dosyasından okunur. Değişiklikleri uygulamak için dosyayı düzenleyip LEAMP'i yeniden başlatın."
            }
            Self::Greek => {
                "Διαβάζεται από το config.toml. Επεξεργαστείτε το αρχείο και επανεκκινήστε το LEAMP για να εφαρμοστούν οι αλλαγές."
            }
            Self::Hindi => {
                "config.toml से पढ़ा जाता है। बदलाव लागू करने के लिए फ़ाइल संपादित करें और LEAMP को पुनः आरंभ करें।"
            }
            Self::Chinese => "读取自 config.toml。编辑该文件并重启 LEAMP 以应用更改。",
            Self::Swedish => {
                "Läses från config.toml. Redigera filen och starta om LEAMP för att tillämpa ändringarna."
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
    pub fn restore_failures_title(self) -> &'static str {
        match self {
            Self::English => "Some projects did not restore at startup",
            Self::Italiano => "Alcuni progetti non sono stati riavviati all'avvio",
            Self::Shqip => "Disa projekte nuk u rikthyen në nisje",
            Self::Spanish => "Algunos proyectos no se restauraron al inicio",
            Self::French => "Certains projets n'ont pas été restaurés au démarrage",
            Self::Portuguese => "Alguns projetos não foram restaurados no arranque",
            Self::Russian => "Некоторые проекты не были восстановлены при запуске",
            Self::Polish => "Niektóre projekty nie zostały przywrócone przy starcie",
            Self::Ukrainian => "Деякі проєкти не вдалося відновити під час запуску",
            Self::Turkish => "Bazı projeler başlangıçta geri yüklenemedi",
            Self::Greek => "Ορισμένα έργα δεν αποκαταστάθηκαν κατά την εκκίνηση",
            Self::Hindi => "कुछ प्रोजेक्ट शुरू में पुनर्स्थापित नहीं हो सके",
            Self::Chinese => "部分项目在启动时未能恢复",
            Self::Swedish => "Vissa projekt kunde inte återställas vid starten",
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
            Self::English => "Stops LEAMP and all projects. Source files and databases are kept.",
            Self::Italiano => {
                "Ferma LEAMP e tutti i progetti attivi. Sorgenti e dati dei database restano."
            }
            Self::Shqip => "Ndalon LEAMP dhe projektet aktive. Skedarët dhe të dhënat ruhen.",
            Self::Spanish => {
                "Detiene LEAMP y todos los proyectos activos. Los archivos de origen y los datos de las bases de datos se conservan."
            }
            Self::French => {
                "Arrête LEAMP et tous les projets actifs. Les fichiers source et les données des bases sont conservés."
            }
            Self::Portuguese => {
                "Para o LEAMP e todos os projetos ativos. Os ficheiros de origem e os dados das bases de dados são mantidos."
            }
            Self::Russian => {
                "Останавливает LEAMP и все активные проекты. Исходные файлы и данные баз сохраняются."
            }
            Self::Polish => {
                "Zatrzymuje LEAMP i wszystkie aktywne projekty. Pliki źródłowe i dane baz danych zostają zachowane."
            }
            Self::Ukrainian => {
                "Зупиняє LEAMP і всі активні проєкти. Вихідні файли та дані баз зберігаються."
            }
            Self::Turkish => {
                "LEAMP'i ve tüm etkin projeleri durdurur. Kaynak dosyalar ve veritabanı verileri korunur."
            }
            Self::Greek => {
                "Σταματά το LEAMP και όλα τα ενεργά έργα. Τα αρχεία πηγαίου κώδικα και τα δεδομένα των βάσεων διατηρούνται."
            }
            Self::Hindi => {
                "LEAMP और सभी सक्रिय प्रोजेक्ट बंद करता है। स्रोत फ़ाइलें और डेटाबेस डेटा सुरक्षित रहते हैं।"
            }
            Self::Chinese => "停止 LEAMP 和所有活跃项目。源文件和数据库数据会保留。",
            Self::Swedish => {
                "Stoppar LEAMP och alla aktiva projekt. Källfiler och databasdata behålls."
            }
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
            Self::English => "Use these values in your app's config. LEAMP won't edit your files.",
            Self::Italiano => {
                "Usa questi valori nella configurazione dell'app. LEAMP non modifica il file .env."
            }
            Self::Shqip => {
                "Përdor këto vlera në konfigurimin e aplikacionit. LEAMP nuk ndryshon skedarin .env."
            }
            Self::Spanish => {
                "Usa estos valores en la configuración de tu app. LEAMP no modifica tu archivo .env."
            }
            Self::French => {
                "Utilisez ces valeurs dans la configuration de votre app. LEAMP ne modifie pas votre fichier .env."
            }
            Self::Portuguese => {
                "Use estes valores na configuração da sua app. O LEAMP não altera o seu ficheiro .env."
            }
            Self::Russian => {
                "Используйте эти значения в конфигурации приложения. LEAMP не изменяет ваш файл .env."
            }
            Self::Polish => {
                "Użyj tych wartości w konfiguracji aplikacji. LEAMP nie modyfikuje pliku .env."
            }
            Self::Ukrainian => {
                "Використовуйте ці значення в конфігурації застосунку. LEAMP не змінює ваш файл .env."
            }
            Self::Turkish => {
                "Bu değerleri uygulamanızın yapılandırmasında kullanın. LEAMP .env dosyanızı değiştirmez."
            }
            Self::Greek => {
                "Χρησιμοποιήστε αυτές τις τιμές στη ρύθμιση της εφαρμογής σας. Το LEAMP δεν τροποποιεί το αρχείο .env."
            }
            Self::Hindi => {
                "इन मानों को अपने ऐप की कॉन्फ़िगरेशन में उपयोग करें। LEAMP आपकी .env फ़ाइल नहीं बदलता।"
            }
            Self::Chinese => "在应用配置中使用这些值。LEAMP 不会修改你的 .env 文件。",
            Self::Swedish => {
                "Använd dessa värden i appens konfiguration. LEAMP redigerar inte din .env-fil."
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
            Self::English => copy::LEAMP_STOPPED,
            Self::Italiano => "LEAMP fermato",
            Self::Shqip => "LEAMP u ndalua",
            Self::Spanish => "LEAMP detenido",
            Self::French => "LEAMP arrêté",
            Self::Portuguese => "LEAMP parado",
            Self::Russian => "LEAMP остановлен",
            Self::Polish => "LEAMP zatrzymany",
            Self::Ukrainian => "LEAMP зупинено",
            Self::Turkish => "LEAMP durduruldu",
            Self::Greek => "Το LEAMP σταμάτησε",
            Self::Hindi => "LEAMP बंद हो गया",
            Self::Chinese => "LEAMP 已停止",
            Self::Swedish => "LEAMP stoppat",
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
                "Install the shims to run project tools from any terminal without a leamp prefix. Setup installs them by default."
            }
            Self::Italiano => {
                "Installa gli shim per usare gli strumenti del progetto da qualsiasi terminale senza il prefisso leamp. Il setup li installa per impostazione predefinita."
            }
            Self::Shqip => {
                "Instalo shim-t për të përdorur mjetet e projektit nga çdo terminal pa prefiksin leamp. Konfigurimi fillestar i instalon ato si parazgjedhje."
            }
            Self::Spanish => {
                "Instala los shims para usar las herramientas del proyecto desde cualquier terminal sin el prefijo leamp. La configuración inicial los instala de forma predeterminada."
            }
            Self::French => {
                "Installez les shims pour utiliser les outils du projet depuis n’importe quel terminal sans le préfixe leamp. La configuration initiale les installe par défaut."
            }
            Self::Portuguese => {
                "Instale os shims para usar as ferramentas do projeto em qualquer terminal sem o prefixo leamp. A configuração inicial os instala por padrão."
            }
            Self::Russian => {
                "Установите шимы, чтобы запускать инструменты проекта из любого терминала без префикса leamp. Первичная настройка устанавливает их по умолчанию."
            }
            Self::Polish => {
                "Zainstaluj shimy, aby używać narzędzi projektu z dowolnego terminala bez prefiksu leamp. Konfiguracja wstępna instaluje je domyślnie."
            }
            Self::Ukrainian => {
                "Встановіть шими, щоб запускати інструменти проєкту з будь-якого термінала без префікса leamp. Початкове налаштування встановлює їх типово."
            }
            Self::Turkish => {
                "Proje araçlarını leamp öneki olmadan her terminalden çalıştırmak için shim'leri kurun. İlk kurulum bunları varsayılan olarak kurar."
            }
            Self::Greek => {
                "Εγκαταστήστε τα shims για να χρησιμοποιείτε τα εργαλεία του έργου από οποιοδήποτε τερματικό χωρίς το πρόθεμα leamp. Η αρχική ρύθμιση τα εγκαθιστά από προεπιλογή."
            }
            Self::Hindi => {
                "leamp उपसर्ग के बिना किसी भी टर्मिनल से प्रोजेक्ट टूल चलाने के लिए शिम इंस्टॉल करें। सेटअप उन्हें डिफ़ॉल्ट रूप से इंस्टॉल करता है।"
            }
            Self::Chinese => {
                "安装 Shim 后，可在任意终端运行项目工具，无需 leamp 前缀。初始设置会默认安装。"
            }
            Self::Swedish => {
                "Installera shimarna för att köra projektverktyg från vilken terminal som helst utan leamp-prefixet. Den inledande konfigurationen installerar dem som standard."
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
                "The shims and the LEAMP block in the shell startup file will be removed. Project runtimes remain available through leamp commands and the desktop app."
            }
            Self::Italiano => {
                "Verranno rimossi gli shim e il blocco LEAMP nel file di avvio della shell. I runtime dei progetti restano disponibili tramite i comandi leamp e l'app desktop."
            }
            Self::Shqip => {
                "Shim-t dhe blloku LEAMP në skedarin e nisjes së shell-it do të hiqen. Runtime-t e projekteve mbeten të disponueshme përmes komandave leamp dhe aplikacionit desktop."
            }
            Self::Spanish => {
                "Se quitarán los shims y el bloque de LEAMP del archivo de inicio de la shell. Los runtimes de los proyectos siguen disponibles mediante los comandos leamp y la aplicación de escritorio."
            }
            Self::French => {
                "Les shims et le bloc LEAMP du fichier de démarrage du shell seront supprimés. Les runtimes des projets restent disponibles via les commandes leamp et l’application de bureau."
            }
            Self::Portuguese => {
                "Os shims e o bloco LEAMP no arquivo de inicialização do shell serão removidos. Os runtimes dos projetos continuam disponíveis pelos comandos leamp e pelo aplicativo desktop."
            }
            Self::Russian => {
                "Шимы и блок LEAMP в файле запуска оболочки будут удалены. Среды проектов останутся доступны через команды leamp и настольное приложение."
            }
            Self::Polish => {
                "Shimy i blok LEAMP w pliku startowym powłoki zostaną usunięte. Środowiska projektów pozostaną dostępne przez polecenia leamp i aplikację desktopową."
            }
            Self::Ukrainian => {
                "Шими та блок LEAMP у файлі запуску оболонки буде видалено. Середовища проєктів залишаться доступними через команди leamp і настільний застосунок."
            }
            Self::Turkish => {
                "Shim'ler ve kabuk başlangıç dosyasındaki LEAMP bloğu kaldırılacak. Proje çalışma ortamları leamp komutları ve masaüstü uygulamasıyla kullanılabilir kalır."
            }
            Self::Greek => {
                "Τα shims και το μπλοκ LEAMP στο αρχείο εκκίνησης του κελύφους θα αφαιρεθούν. Τα περιβάλλοντα έργων παραμένουν διαθέσιμα μέσω εντολών leamp και της εφαρμογής επιφάνειας εργασίας."
            }
            Self::Hindi => {
                "शिम और शेल स्टार्टअप फ़ाइल में LEAMP ब्लॉक हटा दिए जाएँगे। प्रोजेक्ट रनटाइम leamp कमांड और डेस्कटॉप ऐप से उपलब्ध रहेंगे।"
            }
            Self::Chinese => {
                "将移除 Shim 以及 Shell 启动文件中的 LEAMP 区块。项目运行时仍可通过 leamp 命令和桌面应用使用。"
            }
            Self::Swedish => {
                "Shimarna och LEAMP-blocket i skalets startfil tas bort. Projektens körmiljöer är fortfarande tillgängliga via leamp-kommandon och skrivbordsappen."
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

    pub fn nav_logs(self) -> &'static str {
        match self {
            Self::English => "Logs",
            Self::Italiano => "Log",
            Self::Shqip => "Regjistrat",
            Self::Spanish => "Registros",
            Self::French => "Journaux",
            Self::Portuguese => "Registos",
            Self::Russian => "Журналы",
            Self::Polish => "Dzienniki",
            Self::Ukrainian => "Журнали",
            Self::Turkish => "Günlükler",
            Self::Greek => "Αρχεία καταγραφής",
            Self::Hindi => "लॉग",
            Self::Chinese => "日志",
            Self::Swedish => "Loggar",
        }
    }

    pub fn personalize(self) -> &'static str {
        match self {
            Self::English => "Customize",
            Self::Italiano => "Personalizza",
            Self::Shqip => "Personalizo",
            Self::Spanish => "Personalizar",
            Self::French => "Personnaliser",
            Self::Portuguese => "Personalizar",
            Self::Russian => "Настроить",
            Self::Polish => "Dostosuj",
            Self::Ukrainian => "Настроїти",
            Self::Turkish => "Özelleştir",
            Self::Greek => "Προσαρμογή",
            Self::Hindi => "अनुकूलित करें",
            Self::Chinese => "自定义",
            Self::Swedish => "Anpassa",
        }
    }

    pub fn advanced(self) -> &'static str {
        match self {
            Self::English => "Advanced",
            Self::Italiano => "Avanzate",
            Self::Shqip => "Të avancuara",
            Self::Spanish => "Avanzado",
            Self::French => "Avancé",
            Self::Portuguese => "Avançado",
            Self::Russian => "Дополнительно",
            Self::Polish => "Zaawansowane",
            Self::Ukrainian => "Додатково",
            Self::Turkish => "Gelişmiş",
            Self::Greek => "Για προχωρημένους",
            Self::Hindi => "उन्नत",
            Self::Chinese => "高级",
            Self::Swedish => "Avancerat",
        }
    }

    pub fn additional_domains_label(self) -> &'static str {
        match self {
            Self::English => "Additional domains",
            Self::Italiano => "Domini aggiuntivi",
            Self::Shqip => "Domaine shtesë",
            Self::Spanish => "Dominios adicionales",
            Self::French => "Domaines supplémentaires",
            Self::Portuguese => "Domínios adicionais",
            Self::Russian => "Дополнительные домены",
            Self::Polish => "Dodatkowe domeny",
            Self::Ukrainian => "Додаткові домени",
            Self::Turkish => "Ek alan adları",
            Self::Greek => "Πρόσθετοι τομείς",
            Self::Hindi => "अतिरिक्त डोमेन",
            Self::Chinese => "附加域名",
            Self::Swedish => "Ytterligare domäner",
        }
    }

    pub fn additional_domains_hint(self) -> &'static str {
        match self {
            Self::English => "One hostname per line",
            Self::Italiano => "Un hostname per riga",
            Self::Shqip => "Një emër host për rresht",
            Self::Spanish => "Un nombre de host por línea",
            Self::French => "Un nom d’hôte par ligne",
            Self::Portuguese => "Um nome de anfitrião por linha",
            Self::Russian => "По одному имени хоста в строке",
            Self::Polish => "Jedna nazwa hosta na wiersz",
            Self::Ukrainian => "Одне ім’я хоста на рядок",
            Self::Turkish => "Her satıra bir ana bilgisayar adı",
            Self::Greek => "Ένα όνομα κεντρικού υπολογιστή ανά γραμμή",
            Self::Hindi => "प्रति पंक्ति एक होस्टनाम",
            Self::Chinese => "每行一个主机名",
            Self::Swedish => "Ett värdnamn per rad",
        }
    }

    pub fn php_settings_title(self) -> &'static str {
        match self {
            Self::English => "PHP settings",
            Self::Italiano => "Impostazioni PHP",
            Self::Shqip => "Cilësimet PHP",
            Self::Spanish => "Ajustes PHP",
            Self::French => "Paramètres PHP",
            Self::Portuguese => "Definições PHP",
            Self::Russian => "Настройки PHP",
            Self::Polish => "Ustawienia PHP",
            Self::Ukrainian => "Налаштування PHP",
            Self::Turkish => "PHP ayarları",
            Self::Greek => "Ρυθμίσεις PHP",
            Self::Hindi => "PHP सेटिंग्स",
            Self::Chinese => "PHP 设置",
            Self::Swedish => "PHP-inställningar",
        }
    }

    pub fn memory_limit_label(self) -> &'static str {
        match self {
            Self::English => "Memory limit",
            Self::Italiano => "Limite memoria",
            Self::Shqip => "Kufiri i memories",
            Self::Spanish => "Límite de memoria",
            Self::French => "Limite de mémoire",
            Self::Portuguese => "Limite de memória",
            Self::Russian => "Лимит памяти",
            Self::Polish => "Limit pamięci",
            Self::Ukrainian => "Ліміт пам’яті",
            Self::Turkish => "Bellek sınırı",
            Self::Greek => "Όριο μνήμης",
            Self::Hindi => "मेमोरी सीमा",
            Self::Chinese => "内存限制",
            Self::Swedish => "Minnesgräns",
        }
    }

    pub fn upload_limit_label(self) -> &'static str {
        match self {
            Self::English => "Upload limit",
            Self::Italiano => "Limite upload",
            Self::Shqip => "Kufiri i ngarkimit",
            Self::Spanish => "Límite de subida",
            Self::French => "Limite d’envoi",
            Self::Portuguese => "Limite de upload",
            Self::Russian => "Лимит загрузки",
            Self::Polish => "Limit przesyłania",
            Self::Ukrainian => "Ліміт завантаження",
            Self::Turkish => "Yükleme sınırı",
            Self::Greek => "Όριο μεταφόρτωσης",
            Self::Hindi => "अपलोड सीमा",
            Self::Chinese => "上传限制",
            Self::Swedish => "Uppladdningsgräns",
        }
    }

    pub fn post_limit_label(self) -> &'static str {
        match self {
            Self::English => "Request size limit",
            Self::Italiano => "Limite richiesta",
            Self::Shqip => "Kufiri i madhësisë së kërkesës",
            Self::Spanish => "Límite de tamaño de solicitud",
            Self::French => "Limite de taille de requête",
            Self::Portuguese => "Limite de tamanho do pedido",
            Self::Russian => "Лимит размера запроса",
            Self::Polish => "Limit rozmiaru żądania",
            Self::Ukrainian => "Ліміт розміру запиту",
            Self::Turkish => "İstek boyutu sınırı",
            Self::Greek => "Όριο μεγέθους αιτήματος",
            Self::Hindi => "अनुरोध आकार सीमा",
            Self::Chinese => "请求大小限制",
            Self::Swedish => "Gräns för förfrågningsstorlek",
        }
    }

    pub fn max_execution_label(self) -> &'static str {
        match self {
            Self::English => "Max execution time (s)",
            Self::Italiano => "Tempo massimo (s)",
            Self::Shqip => "Koha maksimale e ekzekutimit (s)",
            Self::Spanish => "Tiempo máximo de ejecución (s)",
            Self::French => "Temps d’exécution max. (s)",
            Self::Portuguese => "Tempo máximo de execução (s)",
            Self::Russian => "Макс. время выполнения (с)",
            Self::Polish => "Maks. czas wykonania (s)",
            Self::Ukrainian => "Макс. час виконання (с)",
            Self::Turkish => "Azami çalışma süresi (sn)",
            Self::Greek => "Μέγιστος χρόνος εκτέλεσης (δ)",
            Self::Hindi => "अधिकतम निष्पादन समय (से.)",
            Self::Chinese => "最大执行时间（秒）",
            Self::Swedish => "Max körtid (s)",
        }
    }

    pub fn display_errors_label(self) -> &'static str {
        match self {
            Self::English => "Display PHP errors",
            Self::Italiano => "Mostra errori PHP",
            Self::Shqip => "Shfaq gabimet PHP",
            Self::Spanish => "Mostrar errores de PHP",
            Self::French => "Afficher les erreurs PHP",
            Self::Portuguese => "Mostrar erros de PHP",
            Self::Russian => "Показывать ошибки PHP",
            Self::Polish => "Pokazuj błędy PHP",
            Self::Ukrainian => "Показувати помилки PHP",
            Self::Turkish => "PHP hatalarını göster",
            Self::Greek => "Εμφάνιση σφαλμάτων PHP",
            Self::Hindi => "PHP त्रुटियाँ दिखाएँ",
            Self::Chinese => "显示 PHP 错误",
            Self::Swedish => "Visa PHP-fel",
        }
    }

    pub fn state_on(self) -> &'static str {
        match self {
            Self::English => "on",
            Self::Italiano => "sì",
            Self::Shqip => "po",
            Self::Spanish => "sí",
            Self::French => "oui",
            Self::Portuguese => "sim",
            Self::Russian => "вкл",
            Self::Polish => "wł.",
            Self::Ukrainian => "увімк.",
            Self::Turkish => "açık",
            Self::Greek => "ναι",
            Self::Hindi => "चालू",
            Self::Chinese => "开",
            Self::Swedish => "på",
        }
    }

    pub fn state_off(self) -> &'static str {
        match self {
            Self::English => "off",
            Self::Italiano => "no",
            Self::Shqip => "jo",
            Self::Spanish => "no",
            Self::French => "non",
            Self::Portuguese => "não",
            Self::Russian => "выкл",
            Self::Polish => "wył.",
            Self::Ukrainian => "вимк.",
            Self::Turkish => "kapalı",
            Self::Greek => "όχι",
            Self::Hindi => "बंद",
            Self::Chinese => "关",
            Self::Swedish => "av",
        }
    }

    pub fn xdebug_label(self) -> &'static str {
        match self {
            Self::English => "Xdebug",
            Self::Italiano => "Xdebug",
            Self::Shqip => "Xdebug",
            Self::Spanish => "Xdebug",
            Self::French => "Xdebug",
            Self::Portuguese => "Xdebug",
            Self::Russian => "Xdebug",
            Self::Polish => "Xdebug",
            Self::Ukrainian => "Xdebug",
            Self::Turkish => "Xdebug",
            Self::Greek => "Xdebug",
            Self::Hindi => "Xdebug",
            Self::Chinese => "Xdebug",
            Self::Swedish => "Xdebug",
        }
    }

    pub fn xdebug_enable(self) -> &'static str {
        match self {
            Self::English => "Enable Xdebug",
            Self::Italiano => "Attiva Xdebug",
            Self::Shqip => "Aktivizo Xdebug",
            Self::Spanish => "Activar Xdebug",
            Self::French => "Activer Xdebug",
            Self::Portuguese => "Ativar Xdebug",
            Self::Russian => "Включить Xdebug",
            Self::Polish => "Włącz Xdebug",
            Self::Ukrainian => "Увімкнути Xdebug",
            Self::Turkish => "Xdebug'ı etkinleştir",
            Self::Greek => "Ενεργοποίηση Xdebug",
            Self::Hindi => "Xdebug सक्षम करें",
            Self::Chinese => "启用 Xdebug",
            Self::Swedish => "Aktivera Xdebug",
        }
    }

    pub fn xdebug_disable(self) -> &'static str {
        match self {
            Self::English => "Disable Xdebug",
            Self::Italiano => "Disattiva Xdebug",
            Self::Shqip => "Çaktivizo Xdebug",
            Self::Spanish => "Desactivar Xdebug",
            Self::French => "Désactiver Xdebug",
            Self::Portuguese => "Desativar Xdebug",
            Self::Russian => "Отключить Xdebug",
            Self::Polish => "Wyłącz Xdebug",
            Self::Ukrainian => "Вимкнути Xdebug",
            Self::Turkish => "Xdebug'ı devre dışı bırak",
            Self::Greek => "Απενεργοποίηση Xdebug",
            Self::Hindi => "Xdebug अक्षम करें",
            Self::Chinese => "禁用 Xdebug",
            Self::Swedish => "Inaktivera Xdebug",
        }
    }

    pub fn xdebug_title(self) -> &'static str {
        match self {
            Self::English => "Xdebug",
            Self::Italiano => "Xdebug",
            Self::Shqip => "Xdebug",
            Self::Spanish => "Xdebug",
            Self::French => "Xdebug",
            Self::Portuguese => "Xdebug",
            Self::Russian => "Xdebug",
            Self::Polish => "Xdebug",
            Self::Ukrainian => "Xdebug",
            Self::Turkish => "Xdebug",
            Self::Greek => "Xdebug",
            Self::Hindi => "Xdebug",
            Self::Chinese => "Xdebug",
            Self::Swedish => "Xdebug",
        }
    }

    pub fn xdebug_diagnostics(self) -> &'static str {
        match self {
            Self::English => "Diagnostics",
            Self::Italiano => "Diagnostica",
            Self::Shqip => "Diagnostika",
            Self::Spanish => "Diagnóstico",
            Self::French => "Diagnostics",
            Self::Portuguese => "Diagnóstico",
            Self::Russian => "Диагностика",
            Self::Polish => "Diagnostyka",
            Self::Ukrainian => "Діагностика",
            Self::Turkish => "Tanılama",
            Self::Greek => "Διαγνωστικά",
            Self::Hindi => "निदान",
            Self::Chinese => "诊断",
            Self::Swedish => "Diagnostik",
        }
    }

    pub fn xdebug_effective_mode(self) -> &'static str {
        match self {
            Self::English => "Effective mode",
            Self::Italiano => "Modalità effettiva",
            Self::Shqip => "Modaliteti efektiv",
            Self::Spanish => "Modo efectivo",
            Self::French => "Mode effectif",
            Self::Portuguese => "Modo efetivo",
            Self::Russian => "Действующий режим",
            Self::Polish => "Tryb efektywny",
            Self::Ukrainian => "Ефективний режим",
            Self::Turkish => "Etkin mod",
            Self::Greek => "Ενεργή λειτουργία",
            Self::Hindi => "प्रभावी मोड",
            Self::Chinese => "生效模式",
            Self::Swedish => "Aktivt läge",
        }
    }

    pub fn xdebug_extension(self) -> &'static str {
        match self {
            Self::English => "Extension",
            Self::Italiano => "Estensione",
            Self::Shqip => "Zgjerimi",
            Self::Spanish => "Extensión",
            Self::French => "Extension",
            Self::Portuguese => "Extensão",
            Self::Russian => "Расширение",
            Self::Polish => "Rozszerzenie",
            Self::Ukrainian => "Розширення",
            Self::Turkish => "Uzantı",
            Self::Greek => "Επέκταση",
            Self::Hindi => "एक्सटेंशन",
            Self::Chinese => "扩展",
            Self::Swedish => "Tillägg",
        }
    }

    pub fn xdebug_available(self) -> &'static str {
        match self {
            Self::English => "available",
            Self::Italiano => "disponibile",
            Self::Shqip => "e disponueshme",
            Self::Spanish => "disponible",
            Self::French => "disponible",
            Self::Portuguese => "disponível",
            Self::Russian => "доступно",
            Self::Polish => "dostępne",
            Self::Ukrainian => "доступно",
            Self::Turkish => "kullanılabilir",
            Self::Greek => "διαθέσιμο",
            Self::Hindi => "उपलब्ध",
            Self::Chinese => "可用",
            Self::Swedish => "tillgänglig",
        }
    }

    pub fn xdebug_unavailable(self) -> &'static str {
        match self {
            Self::English => "unavailable",
            Self::Italiano => "non disponibile",
            Self::Shqip => "e padisponueshme",
            Self::Spanish => "no disponible",
            Self::French => "indisponible",
            Self::Portuguese => "indisponível",
            Self::Russian => "недоступно",
            Self::Polish => "niedostępne",
            Self::Ukrainian => "недоступно",
            Self::Turkish => "kullanılamıyor",
            Self::Greek => "μη διαθέσιμο",
            Self::Hindi => "अनुपलब्ध",
            Self::Chinese => "不可用",
            Self::Swedish => "otillgänglig",
        }
    }

    pub fn xdebug_client(self) -> &'static str {
        match self {
            Self::English => "Debug client",
            Self::Italiano => "Client di debug",
            Self::Shqip => "Klienti i debug",
            Self::Spanish => "Cliente de depuración",
            Self::French => "Client de débogage",
            Self::Portuguese => "Cliente de depuração",
            Self::Russian => "Клиент отладки",
            Self::Polish => "Klient debugowania",
            Self::Ukrainian => "Клієнт налагодження",
            Self::Turkish => "Hata ayıklama istemcisi",
            Self::Greek => "Πελάτης αποσφαλμάτωσης",
            Self::Hindi => "डीबग क्लाइंट",
            Self::Chinese => "调试客户端",
            Self::Swedish => "Felsökningsklient",
        }
    }

    pub fn xdebug_output(self) -> &'static str {
        match self {
            Self::English => "Output folder",
            Self::Italiano => "Cartella output",
            Self::Shqip => "Dosja e daljes",
            Self::Spanish => "Carpeta de salida",
            Self::French => "Dossier de sortie",
            Self::Portuguese => "Pasta de saída",
            Self::Russian => "Папка вывода",
            Self::Polish => "Folder wyników",
            Self::Ukrainian => "Тека виведення",
            Self::Turkish => "Çıktı klasörü",
            Self::Greek => "Φάκελος εξόδου",
            Self::Hindi => "आउटपुट फ़ोल्डर",
            Self::Chinese => "输出文件夹",
            Self::Swedish => "Utdatamapp",
        }
    }

    pub fn cms_title(self) -> &'static str {
        match self {
            Self::English => "CMS database connection",
            Self::Italiano => "Connessione database CMS",
            Self::Shqip => "Lidhja e bazës së të dhënave CMS",
            Self::Spanish => "Conexión de base de datos del CMS",
            Self::French => "Connexion à la base de données du CMS",
            Self::Portuguese => "Ligação à base de dados do CMS",
            Self::Russian => "Подключение CMS к базе данных",
            Self::Polish => "Połączenie bazy danych CMS",
            Self::Ukrainian => "Підключення бази даних CMS",
            Self::Turkish => "CMS veritabanı bağlantısı",
            Self::Greek => "Σύνδεση βάσης δεδομένων CMS",
            Self::Hindi => "CMS डेटाबेस कनेक्शन",
            Self::Chinese => "CMS 数据库连接",
            Self::Swedish => "CMS-databasanslutning",
        }
    }

    pub fn cms_body(self) -> &'static str {
        match self {
            Self::English => {
                "Manage a database block inside the CMS configuration file, with backup and rollback."
            }
            Self::Italiano => {
                "Gestisci un blocco database nel file di configurazione del CMS, con backup e ripristino."
            }
            Self::Shqip => {
                "Menaxho një bllok baze të dhënash në skedarin e konfigurimit të CMS-it, me kopje rezervë dhe rikthim."
            }
            Self::Spanish => {
                "Gestiona un bloque de base de datos dentro del archivo de configuración del CMS, con copia de seguridad y restauración."
            }
            Self::French => {
                "Gérez un bloc de base de données dans le fichier de configuration du CMS, avec sauvegarde et restauration."
            }
            Self::Portuguese => {
                "Gerir um bloco de base de dados no ficheiro de configuração do CMS, com cópia de segurança e reposição."
            }
            Self::Russian => {
                "Управляйте блоком базы данных в файле конфигурации CMS с резервным копированием и восстановлением."
            }
            Self::Polish => {
                "Zarządzaj blokiem bazy danych w pliku konfiguracyjnym CMS, z kopią zapasową i przywracaniem."
            }
            Self::Ukrainian => {
                "Керуйте блоком бази даних у файлі конфігурації CMS із резервним копіюванням і відновленням."
            }
            Self::Turkish => {
                "CMS yapılandırma dosyasındaki veritabanı bloğunu yedekleme ve geri yükleme ile yönetin."
            }
            Self::Greek => {
                "Διαχειριστείτε ένα μπλοκ βάσης δεδομένων στο αρχείο ρυθμίσεων του CMS, με αντίγραφο ασφαλείας και επαναφορά."
            }
            Self::Hindi => "बैकअप और रोलबैक के साथ CMS कॉन्फ़िगरेशन फ़ाइल के अंदर डेटाबेस ब्लॉक प्रबंधित करें।",
            Self::Chinese => "在 CMS 配置文件中管理数据库块，支持备份与回滚。",
            Self::Swedish => {
                "Hantera ett databasblock i CMS:ets konfigurationsfil med säkerhetskopia och återställning."
            }
        }
    }

    pub fn cms_refresh(self) -> &'static str {
        match self {
            Self::English => "Refresh preview",
            Self::Italiano => "Aggiorna anteprima",
            Self::Shqip => "Rifresko pamjen paraprake",
            Self::Spanish => "Actualizar vista previa",
            Self::French => "Actualiser l’aperçu",
            Self::Portuguese => "Atualizar pré-visualização",
            Self::Russian => "Обновить предпросмотр",
            Self::Polish => "Odśwież podgląd",
            Self::Ukrainian => "Оновити попередній перегляд",
            Self::Turkish => "Önizlemeyi yenile",
            Self::Greek => "Ανανέωση προεπισκόπησης",
            Self::Hindi => "पूर्वावलोकन रीफ़्रेश करें",
            Self::Chinese => "刷新预览",
            Self::Swedish => "Uppdatera förhandsvisning",
        }
    }

    pub fn cms_apply(self) -> &'static str {
        match self {
            Self::English => "Apply connection",
            Self::Italiano => "Applica connessione",
            Self::Shqip => "Apliko lidhjen",
            Self::Spanish => "Aplicar conexión",
            Self::French => "Appliquer la connexion",
            Self::Portuguese => "Aplicar ligação",
            Self::Russian => "Применить подключение",
            Self::Polish => "Zastosuj połączenie",
            Self::Ukrainian => "Застосувати підключення",
            Self::Turkish => "Bağlantıyı uygula",
            Self::Greek => "Εφαρμογή σύνδεσης",
            Self::Hindi => "कनेक्शन लागू करें",
            Self::Chinese => "应用连接",
            Self::Swedish => "Tillämpa anslutning",
        }
    }

    pub fn cms_remove(self) -> &'static str {
        match self {
            Self::English => "Remove block",
            Self::Italiano => "Rimuovi blocco",
            Self::Shqip => "Hiq bllokun",
            Self::Spanish => "Quitar bloque",
            Self::French => "Supprimer le bloc",
            Self::Portuguese => "Remover bloco",
            Self::Russian => "Удалить блок",
            Self::Polish => "Usuń blok",
            Self::Ukrainian => "Видалити блок",
            Self::Turkish => "Bloğu kaldır",
            Self::Greek => "Αφαίρεση μπλοκ",
            Self::Hindi => "ब्लॉक हटाएँ",
            Self::Chinese => "移除块",
            Self::Swedish => "Ta bort block",
        }
    }

    pub fn cms_rollback(self) -> &'static str {
        match self {
            Self::English => "Restore backup",
            Self::Italiano => "Ripristina backup",
            Self::Shqip => "Rikthe kopjen rezervë",
            Self::Spanish => "Restaurar copia de seguridad",
            Self::French => "Restaurer la sauvegarde",
            Self::Portuguese => "Repor cópia de segurança",
            Self::Russian => "Восстановить копию",
            Self::Polish => "Przywróć kopię zapasową",
            Self::Ukrainian => "Відновити резервну копію",
            Self::Turkish => "Yedeği geri yükle",
            Self::Greek => "Επαναφορά αντιγράφου ασφαλείας",
            Self::Hindi => "बैकअप पुनर्स्थापित करें",
            Self::Chinese => "恢复备份",
            Self::Swedish => "Återställ säkerhetskopia",
        }
    }

    pub fn cms_target(self) -> &'static str {
        match self {
            Self::English => "Configuration file",
            Self::Italiano => "File di configurazione",
            Self::Shqip => "Skedari i konfigurimit",
            Self::Spanish => "Archivo de configuración",
            Self::French => "Fichier de configuration",
            Self::Portuguese => "Ficheiro de configuração",
            Self::Russian => "Файл конфигурации",
            Self::Polish => "Plik konfiguracyjny",
            Self::Ukrainian => "Файл конфігурації",
            Self::Turkish => "Yapılandırma dosyası",
            Self::Greek => "Αρχείο ρυθμίσεων",
            Self::Hindi => "कॉन्फ़िगरेशन फ़ाइल",
            Self::Chinese => "配置文件",
            Self::Swedish => "Konfigurationsfil",
        }
    }

    pub fn cms_status_applied(self) -> &'static str {
        match self {
            Self::English => "Applied",
            Self::Italiano => "Applicato",
            Self::Shqip => "Aplikuar",
            Self::Spanish => "Aplicado",
            Self::French => "Appliqué",
            Self::Portuguese => "Aplicado",
            Self::Russian => "Применено",
            Self::Polish => "Zastosowano",
            Self::Ukrainian => "Застосовано",
            Self::Turkish => "Uygulandı",
            Self::Greek => "Εφαρμόστηκε",
            Self::Hindi => "लागू",
            Self::Chinese => "已应用",
            Self::Swedish => "Tillämpad",
        }
    }

    pub fn cms_status_not_applied(self) -> &'static str {
        match self {
            Self::English => "Not applied",
            Self::Italiano => "Non applicato",
            Self::Shqip => "Nuk është aplikuar",
            Self::Spanish => "No aplicado",
            Self::French => "Non appliqué",
            Self::Portuguese => "Não aplicado",
            Self::Russian => "Не применено",
            Self::Polish => "Nie zastosowano",
            Self::Ukrainian => "Не застосовано",
            Self::Turkish => "Uygulanmadı",
            Self::Greek => "Δεν εφαρμόστηκε",
            Self::Hindi => "लागू नहीं",
            Self::Chinese => "未应用",
            Self::Swedish => "Inte tillämpad",
        }
    }

    pub fn cms_backup(self) -> &'static str {
        match self {
            Self::English => "Backup available",
            Self::Italiano => "Backup disponibile",
            Self::Shqip => "Kopja rezervë e disponueshme",
            Self::Spanish => "Copia de seguridad disponible",
            Self::French => "Sauvegarde disponible",
            Self::Portuguese => "Cópia de segurança disponível",
            Self::Russian => "Резервная копия доступна",
            Self::Polish => "Kopia zapasowa dostępna",
            Self::Ukrainian => "Резервна копія доступна",
            Self::Turkish => "Yedek mevcut",
            Self::Greek => "Διαθέσιμο αντίγραφο ασφαλείας",
            Self::Hindi => "बैकअप उपलब्ध",
            Self::Chinese => "有备份",
            Self::Swedish => "Säkerhetskopia finns",
        }
    }

    pub fn cms_no_backup(self) -> &'static str {
        match self {
            Self::English => "No backup",
            Self::Italiano => "Nessun backup",
            Self::Shqip => "Pa kopje rezervë",
            Self::Spanish => "Sin copia de seguridad",
            Self::French => "Aucune sauvegarde",
            Self::Portuguese => "Sem cópia de segurança",
            Self::Russian => "Нет резервной копии",
            Self::Polish => "Brak kopii zapasowej",
            Self::Ukrainian => "Немає резервної копії",
            Self::Turkish => "Yedek yok",
            Self::Greek => "Χωρίς αντίγραφο ασφαλείας",
            Self::Hindi => "कोई बैकअप नहीं",
            Self::Chinese => "无备份",
            Self::Swedish => "Ingen säkerhetskopia",
        }
    }

    pub fn cms_not_applicable(self) -> &'static str {
        match self {
            Self::English => "Not available",
            Self::Italiano => "Non disponibile",
            Self::Shqip => "E padisponueshme",
            Self::Spanish => "No disponible",
            Self::French => "Indisponible",
            Self::Portuguese => "Indisponível",
            Self::Russian => "Недоступно",
            Self::Polish => "Niedostępne",
            Self::Ukrainian => "Недоступно",
            Self::Turkish => "Kullanılamıyor",
            Self::Greek => "Μη διαθέσιμο",
            Self::Hindi => "अनुपलब्ध",
            Self::Chinese => "不可用",
            Self::Swedish => "Inte tillgänglig",
        }
    }

    pub fn cms_preview_label(self) -> &'static str {
        match self {
            Self::English => "Block preview",
            Self::Italiano => "Anteprima blocco",
            Self::Shqip => "Pamja paraprake e bllokut",
            Self::Spanish => "Vista previa del bloque",
            Self::French => "Aperçu du bloc",
            Self::Portuguese => "Pré-visualização do bloco",
            Self::Russian => "Предпросмотр блока",
            Self::Polish => "Podgląd bloku",
            Self::Ukrainian => "Попередній перегляд блоку",
            Self::Turkish => "Blok önizlemesi",
            Self::Greek => "Προεπισκόπηση μπλοκ",
            Self::Hindi => "ब्लॉक पूर्वावलोकन",
            Self::Chinese => "块预览",
            Self::Swedish => "Blockförhandsvisning",
        }
    }

    pub fn cms_status_label(self) -> &'static str {
        match self {
            Self::English => "Status",
            Self::Italiano => "Stato",
            Self::Shqip => "Statusi",
            Self::Spanish => "Estado",
            Self::French => "Statut",
            Self::Portuguese => "Estado",
            Self::Russian => "Статус",
            Self::Polish => "Status",
            Self::Ukrainian => "Статус",
            Self::Turkish => "Durum",
            Self::Greek => "Κατάσταση",
            Self::Hindi => "स्थिति",
            Self::Chinese => "状态",
            Self::Swedish => "Status",
        }
    }

    pub fn cms_confirm_apply(self, name: &str) -> String {
        match self {
            Self::English => format!(
                "Apply the LEAMP database block to the configuration of `{name}`? The original file is saved as a backup."
            ),
            Self::Italiano => format!(
                "Applicare il blocco database di LEAMP alla configurazione di `{name}`? Il file originale viene salvato come backup."
            ),
            Self::Shqip => format!(
                "Të aplikohet blloku i bazës së të dhënave LEAMP në konfigurimin e `{name}`? Skedari origjinal ruhet si kopje rezervë."
            ),
            Self::Spanish => format!(
                "¿Aplicar el bloque de base de datos de LEAMP a la configuración de `{name}`? El archivo original se guarda como copia de seguridad."
            ),
            Self::French => format!(
                "Appliquer le bloc de base de données LEAMP à la configuration de `{name}` ? Le fichier d’origine est enregistré comme sauvegarde."
            ),
            Self::Portuguese => format!(
                "Aplicar o bloco de base de dados do LEAMP à configuração de `{name}`? O ficheiro original é guardado como cópia de segurança."
            ),
            Self::Russian => format!(
                "Применить блок базы данных LEAMP к конфигурации `{name}`? Исходный файл будет сохранён как резервная копия."
            ),
            Self::Polish => format!(
                "Zastosować blok bazy danych LEAMP w konfiguracji `{name}`? Oryginalny plik zostanie zapisany jako kopia zapasowa."
            ),
            Self::Ukrainian => format!(
                "Застосувати блок бази даних LEAMP до конфігурації `{name}`? Оригінальний файл буде збережено як резервну копію."
            ),
            Self::Turkish => format!(
                "`{name}` yapılandırmasına LEAMP veritabanı bloğu uygulansın mı? Özgün dosya yedek olarak kaydedilir."
            ),
            Self::Greek => format!(
                "Να εφαρμοστεί το μπλοκ βάσης δεδομένων LEAMP στη ρύθμιση του `{name}`; Το αρχικό αρχείο αποθηκεύεται ως αντίγραφο ασφαλείας."
            ),
            Self::Hindi => format!(
                "`{name}` के कॉन्फ़िगरेशन पर LEAMP डेटाबेस ब्लॉक लागू करें? मूल फ़ाइल बैकअप के रूप में सहेजी जाती है।"
            ),
            Self::Chinese => {
                format!("将 LEAMP 数据库块应用到 `{name}` 的配置？原文件将保存为备份。")
            }
            Self::Swedish => format!(
                "Tillämpa LEAMP-databasblocket i konfigurationen för `{name}`? Originalfilen sparas som säkerhetskopia."
            ),
        }
    }

    pub fn cms_confirm_remove(self, name: &str) -> String {
        match self {
            Self::English => format!(
                "Remove the LEAMP database block from the configuration of `{name}`? Other content is preserved."
            ),
            Self::Italiano => format!(
                "Rimuovere il blocco database di LEAMP dalla configurazione di `{name}`? Gli altri contenuti restano invariati."
            ),
            Self::Shqip => format!(
                "Të hiqet blloku i bazës së të dhënave LEAMP nga konfigurimi i `{name}`? Përmbajtja tjetër ruhet."
            ),
            Self::Spanish => format!(
                "¿Quitar el bloque de base de datos de LEAMP de la configuración de `{name}`? El resto del contenido se conserva."
            ),
            Self::French => format!(
                "Supprimer le bloc de base de données LEAMP de la configuration de `{name}` ? Le reste du contenu est conservé."
            ),
            Self::Portuguese => format!(
                "Remover o bloco de base de dados do LEAMP da configuração de `{name}`? O restante conteúdo é preservado."
            ),
            Self::Russian => format!(
                "Удалить блок базы данных LEAMP из конфигурации `{name}`? Остальное содержимое сохранится."
            ),
            Self::Polish => format!(
                "Usunąć blok bazy danych LEAMP z konfiguracji `{name}`? Pozostała zawartość zostanie zachowana."
            ),
            Self::Ukrainian => format!(
                "Видалити блок бази даних LEAMP із конфігурації `{name}`? Інший вміст буде збережено."
            ),
            Self::Turkish => format!(
                "`{name}` yapılandırmasından LEAMP veritabanı bloğu kaldırılsın mı? Diğer içerik korunur."
            ),
            Self::Greek => format!(
                "Να αφαιρεθεί το μπλοκ βάσης δεδομένων LEAMP από τη ρύθμιση του `{name}`; Το υπόλοιπο περιεχόμενο διατηρείται."
            ),
            Self::Hindi => {
                format!("`{name}` के कॉन्फ़िगरेशन से LEAMP डेटाबेस ब्लॉक हटाएँ? अन्य सामग्री सुरक्षित रहती है।")
            }
            Self::Chinese => format!("从 `{name}` 的配置中移除 LEAMP 数据库块？其他内容将保留。"),
            Self::Swedish => format!(
                "Ta bort LEAMP-databasblocket från konfigurationen för `{name}`? Övrigt innehåll bevaras."
            ),
        }
    }

    pub fn cms_confirm_rollback(self, name: &str) -> String {
        match self {
            Self::English => format!(
                "Restore the original configuration backup of `{name}`? Later edits to the file are lost."
            ),
            Self::Italiano => format!(
                "Ripristinare il backup originale della configurazione di `{name}`? Le modifiche successive al file vengono perse."
            ),
            Self::Shqip => format!(
                "Të rikthehet kopja rezervë origjinale e konfigurimit të `{name}`? Ndryshimet e mëvonshme në skedar humbasin."
            ),
            Self::Spanish => format!(
                "¿Restaurar la copia de seguridad original de la configuración de `{name}`? Los cambios posteriores al archivo se perderán."
            ),
            Self::French => format!(
                "Restaurer la sauvegarde d’origine de la configuration de `{name}` ? Les modifications ultérieures du fichier seront perdues."
            ),
            Self::Portuguese => format!(
                "Repor a cópia de segurança original da configuração de `{name}`? As alterações posteriores ao ficheiro perdem-se."
            ),
            Self::Russian => format!(
                "Восстановить исходную резервную копию конфигурации `{name}`? Последующие изменения файла будут потеряны."
            ),
            Self::Polish => format!(
                "Przywrócić oryginalną kopię zapasową konfiguracji `{name}`? Późniejsze zmiany w pliku zostaną utracone."
            ),
            Self::Ukrainian => format!(
                "Відновити оригінальну резервну копію конфігурації `{name}`? Пізніші зміни файлу буде втрачено."
            ),
            Self::Turkish => format!(
                "`{name}` yapılandırmasının özgün yedeği geri yüklensin mi? Dosyadaki sonraki değişiklikler kaybolur."
            ),
            Self::Greek => format!(
                "Να επαναφερθεί το αρχικό αντίγραφο ασφαλείας της ρύθμισης του `{name}`; Οι μεταγενέστερες αλλαγές στο αρχείο χάνονται."
            ),
            Self::Hindi => {
                format!("`{name}` के कॉन्फ़िगरेशन का मूल बैकअप पुनर्स्थापित करें? फ़ाइल में बाद के बदलाव खो जाएँगे।")
            }
            Self::Chinese => format!("恢复 `{name}` 配置的原始备份？文件之后的修改将丢失。"),
            Self::Swedish => format!(
                "Återställ den ursprungliga säkerhetskopian av konfigurationen för `{name}`? Senare ändringar i filen förloras."
            ),
        }
    }

    pub fn logs_title(self) -> &'static str {
        match self {
            Self::English => "Logs",
            Self::Italiano => "Log",
            Self::Shqip => "Regjistrat",
            Self::Spanish => "Registros",
            Self::French => "Journaux",
            Self::Portuguese => "Registos",
            Self::Russian => "Журналы",
            Self::Polish => "Dzienniki",
            Self::Ukrainian => "Журнали",
            Self::Turkish => "Günlükler",
            Self::Greek => "Αρχεία καταγραφής",
            Self::Hindi => "लॉग",
            Self::Chinese => "日志",
            Self::Swedish => "Loggar",
        }
    }

    pub fn logs_body(self) -> &'static str {
        match self {
            Self::English => "Browse LEAMP service and project logs.",
            Self::Italiano => "Consulta i log dei servizi e dei progetti LEAMP.",
            Self::Shqip => "Shfleto regjistrat e shërbimeve dhe projekteve LEAMP.",
            Self::Spanish => "Consulta los registros de servicios y proyectos de LEAMP.",
            Self::French => "Consultez les journaux des services et des projets LEAMP.",
            Self::Portuguese => "Consulte os registos dos serviços e projetos LEAMP.",
            Self::Russian => "Просматривайте журналы служб и проектов LEAMP.",
            Self::Polish => "Przeglądaj dzienniki usług i projektów LEAMP.",
            Self::Ukrainian => "Переглядайте журнали служб і проєктів LEAMP.",
            Self::Turkish => "LEAMP hizmet ve proje günlüklerine göz atın.",
            Self::Greek => "Περιηγηθείτε στα αρχεία καταγραφής υπηρεσιών και έργων του LEAMP.",
            Self::Hindi => "LEAMP सेवा और प्रोजेक्ट लॉग ब्राउज़ करें।",
            Self::Chinese => "浏览 LEAMP 服务和项目日志。",
            Self::Swedish => "Bläddra i LEAMP:s tjänst- och projektloggar.",
        }
    }

    pub fn logs_empty(self) -> &'static str {
        match self {
            Self::English => "No log files yet.",
            Self::Italiano => "Nessun file di log.",
            Self::Shqip => "Nuk ka ende skedarë regjistri.",
            Self::Spanish => "Aún no hay archivos de registro.",
            Self::French => "Aucun fichier journal pour le moment.",
            Self::Portuguese => "Ainda não há ficheiros de registo.",
            Self::Russian => "Файлов журнала пока нет.",
            Self::Polish => "Brak plików dziennika.",
            Self::Ukrainian => "Файлів журналу ще немає.",
            Self::Turkish => "Henüz günlük dosyası yok.",
            Self::Greek => "Δεν υπάρχουν ακόμη αρχεία καταγραφής.",
            Self::Hindi => "अभी कोई लॉग फ़ाइल नहीं।",
            Self::Chinese => "暂无日志文件。",
            Self::Swedish => "Inga loggfiler ännu.",
        }
    }

    pub fn logs_select(self) -> &'static str {
        match self {
            Self::English => "Select a log file to read the last lines.",
            Self::Italiano => "Seleziona un file di log per leggere le ultime righe.",
            Self::Shqip => "Zgjidh një skedar regjistri për të lexuar rreshtat e fundit.",
            Self::Spanish => "Selecciona un archivo de registro para leer las últimas líneas.",
            Self::French => "Sélectionnez un fichier journal pour lire les dernières lignes.",
            Self::Portuguese => "Selecione um ficheiro de registo para ler as últimas linhas.",
            Self::Russian => "Выберите файл журнала, чтобы прочитать последние строки.",
            Self::Polish => "Wybierz plik dziennika, aby odczytać ostatnie wiersze.",
            Self::Ukrainian => "Виберіть файл журналу, щоб прочитати останні рядки.",
            Self::Turkish => "Son satırları okumak için bir günlük dosyası seçin.",
            Self::Greek => {
                "Επιλέξτε ένα αρχείο καταγραφής για να διαβάσετε τις τελευταίες γραμμές."
            }
            Self::Hindi => "अंतिम पंक्तियाँ पढ़ने के लिए लॉग फ़ाइल चुनें।",
            Self::Chinese => "选择日志文件以读取最后几行。",
            Self::Swedish => "Välj en loggfil för att läsa de sista raderna.",
        }
    }

    pub fn logs_load_failed(self) -> &'static str {
        match self {
            Self::English => "Couldn't read the logs.",
            Self::Italiano => "Impossibile leggere i log.",
            Self::Shqip => "Regjistrat nuk mund të lexoheshin.",
            Self::Spanish => "No se pudieron leer los registros.",
            Self::French => "Impossible de lire les journaux.",
            Self::Portuguese => "Não foi possível ler os registos.",
            Self::Russian => "Не удалось прочитать журналы.",
            Self::Polish => "Nie można odczytać dzienników.",
            Self::Ukrainian => "Не вдалося прочитати журнали.",
            Self::Turkish => "Günlükler okunamadı.",
            Self::Greek => "Δεν ήταν δυνατή η ανάγνωση των αρχείων καταγραφής.",
            Self::Hindi => "लॉग पढ़े नहीं जा सके।",
            Self::Chinese => "无法读取日志。",
            Self::Swedish => "Det gick inte att läsa loggarna.",
        }
    }

    pub fn logs_earlier_omitted(self) -> &'static str {
        match self {
            Self::English => "Earlier lines are omitted.",
            Self::Italiano => "Le righe precedenti sono omesse.",
            Self::Shqip => "Rreshtat e mëparshëm janë hequr.",
            Self::Spanish => "Se omiten las líneas anteriores.",
            Self::French => "Les lignes précédentes sont omises.",
            Self::Portuguese => "As linhas anteriores foram omitidas.",
            Self::Russian => "Предыдущие строки опущены.",
            Self::Polish => "Wcześniejsze wiersze pominięto.",
            Self::Ukrainian => "Попередні рядки пропущено.",
            Self::Turkish => "Önceki satırlar atlandı.",
            Self::Greek => "Οι προηγούμενες γραμμές παραλείπονται.",
            Self::Hindi => "पहले की पंक्तियाँ छोड़ दी गई हैं।",
            Self::Chinese => "前面的行已省略。",
            Self::Swedish => "Tidigare rader har utelämnats.",
        }
    }

    pub fn request_timed_out(self) -> &'static str {
        match self {
            Self::English => "LEAMP didn't respond. Refresh before trying again.",
            Self::Italiano => "LEAMP non ha risposto. Aggiorna e riprova.",
            Self::Shqip => "LEAMP nuk u përgjigj. Rifresko dhe provo përsëri.",
            Self::Spanish => "LEAMP no respondió. Actualiza e inténtalo de nuevo.",
            Self::French => "LEAMP n’a pas répondu. Actualisez et réessayez.",
            Self::Portuguese => "O LEAMP não respondeu. Atualize e tente novamente.",
            Self::Russian => "LEAMP не ответил. Обновите и повторите попытку.",
            Self::Polish => "LEAMP nie odpowiedział. Odśwież i spróbuj ponownie.",
            Self::Ukrainian => "LEAMP не відповів. Оновіть і спробуйте ще раз.",
            Self::Turkish => "LEAMP yanıt vermedi. Yenileyip tekrar deneyin.",
            Self::Greek => "Το LEAMP δεν απάντησε. Ανανεώστε και δοκιμάστε ξανά.",
            Self::Hindi => "LEAMP से प्रतिक्रिया नहीं मिली। रीफ़्रेश करके फिर प्रयास करें।",
            Self::Chinese => "LEAMP 未响应。请刷新后重试。",
            Self::Swedish => "LEAMP svarade inte. Uppdatera och försök igen.",
        }
    }

    pub fn command_timed_out(self) -> &'static str {
        match self {
            Self::English => {
                "The command timed out. Its outcome may be incomplete; refresh before retrying."
            }
            Self::Italiano => {
                "Il comando è scaduto. Il risultato potrebbe essere incompleto; aggiorna prima di riprovare."
            }
            Self::Shqip => {
                "Komanda skadoi. Rezultati mund të jetë i paplotë; rifresko para se të provosh përsëri."
            }
            Self::Spanish => {
                "El comando agotó el tiempo. El resultado puede estar incompleto; actualiza antes de reintentar."
            }
            Self::French => {
                "La commande a expiré. Son résultat peut être incomplet ; actualisez avant de réessayer."
            }
            Self::Portuguese => {
                "O comando excedeu o tempo. O resultado pode estar incompleto; atualize antes de tentar novamente."
            }
            Self::Russian => {
                "Время ожидания команды истекло. Результат может быть неполным; обновите перед повтором."
            }
            Self::Polish => {
                "Polecenie przekroczyło limit czasu. Wynik może być niepełny; odśwież przed ponowną próbą."
            }
            Self::Ukrainian => {
                "Час очікування команди вичерпано. Результат може бути неповним; оновіть перед повтором."
            }
            Self::Turkish => {
                "Komut zaman aşımına uğradı. Sonuç eksik olabilir; yeniden denemeden önce yenileyin."
            }
            Self::Greek => {
                "Η εντολή έληξε. Το αποτέλεσμα μπορεί να είναι ημιτελές· ανανεώστε πριν δοκιμάσετε ξανά."
            }
            Self::Hindi => {
                "कमांड का समय समाप्त हो गया। परिणाम अधूरा हो सकता है; फिर प्रयास करने से पहले रीफ़्रेश करें।"
            }
            Self::Chinese => "命令已超时，结果可能不完整；请刷新后再重试。",
            Self::Swedish => {
                "Kommandot tog för lång tid. Resultatet kan vara ofullständigt; uppdatera innan du försöker igen."
            }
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

    #[test]
    fn every_language_translates_folder_copy() {
        for lang in Lang::ALL {
            for text in [
                lang.folders_all(),
                lang.folder_new(),
                lang.folder_edit(),
                lang.folder_delete(),
                lang.folder_create(),
                lang.folder_name(),
                lang.folder_none(),
                lang.folder_move_to(),
                lang.folder_empty(),
                lang.folder_projects(),
                lang.folder_projects_hint(),
                lang.folder_name_invalid(),
                lang.folders_load_failed(),
                lang.notice_folder_created(),
                lang.notice_folder_updated(),
                lang.notice_folder_deleted(),
                lang.notice_folder_assigned(),
            ] {
                assert!(!text.trim().is_empty(), "{lang:?}");
            }
            assert!(!lang.folder_delete_body("demo").trim().is_empty());
            assert!(!lang.folder_name_required().trim().is_empty());
            assert!(!lang.folder_name_exists().trim().is_empty());
        }
    }

    #[test]
    fn language_choice_round_trips_through_config() {
        let base = std::env::temp_dir().join(format!(
            "leamp-lang-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        assert_eq!(Lang::load(&base), Lang::Italiano);
        for lang in Lang::ALL {
            lang.save(&base);
            assert_eq!(Lang::load(&base), lang);
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn every_language_translates_add_project_xdebug_cms_and_logs_copy() {
        let english = Lang::English;
        for lang in Lang::ALL {
            assert_ne!(lang.host_label(), "");
            assert_ne!(lang.host_example(), "");
            assert_ne!(lang.logs_body(), "");
            assert_ne!(lang.cms_body(), "");
            assert_ne!(lang.cms_confirm_apply("demo"), "");
            assert_ne!(lang.cms_confirm_remove("demo"), "");
            assert_ne!(lang.cms_confirm_rollback("demo"), "");
            if lang != english {
                assert_ne!(lang.host_label(), english.host_label(), "{lang:?}");
                assert_ne!(lang.host_example(), english.host_example(), "{lang:?}");
                assert_ne!(lang.logs_body(), english.logs_body(), "{lang:?}");
                assert_ne!(lang.cms_body(), english.cms_body(), "{lang:?}");
                assert_ne!(
                    lang.cms_confirm_apply("demo"),
                    english.cms_confirm_apply("demo"),
                    "{lang:?}"
                );
                assert_ne!(
                    lang.cms_confirm_remove("demo"),
                    english.cms_confirm_remove("demo"),
                    "{lang:?}"
                );
                assert_ne!(
                    lang.cms_confirm_rollback("demo"),
                    english.cms_confirm_rollback("demo"),
                    "{lang:?}"
                );
                assert_ne!(lang.state_on(), english.state_on(), "{lang:?}");
                assert_ne!(lang.state_off(), english.state_off(), "{lang:?}");
                assert_ne!(
                    lang.request_timed_out(),
                    english.request_timed_out(),
                    "{lang:?}"
                );
                assert_ne!(
                    lang.command_timed_out(),
                    english.command_timed_out(),
                    "{lang:?}"
                );
            }
        }
    }
}
