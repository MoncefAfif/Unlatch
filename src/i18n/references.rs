use super::Language;

#[rustfmt::skip]
pub(super) fn message(key:&str, lang:Language)->Option<&'static str>{
    let words=match key {
        "Search by name or path" => ["Buscar por nombre o ruta","Nach Name oder Pfad suchen","Rechercher par nom ou chemin","البحث بالاسم أو المسار"],
        "Several apps have this name. Choose the exact registration below." => ["Varias aplicaciones tienen este nombre. Selecciona el registro correcto.","Mehrere Apps haben diesen Namen. Den passenden Eintrag unten auswählen.","Plusieurs applications portent ce nom. Choisissez la bonne entrée ci-dessous.","هناك عدة تطبيقات بهذا الاسم. اختر السجل الصحيح أدناه."],
        "System references" => ["Referencias del sistema","Systemverweise","Références système","مراجع النظام"],
        "Checking system references" => ["Comprobando referencias del sistema","Systemverweise werden geprüft","Vérification des références système","جارٍ فحص مراجع النظام"],
        "Services" => ["Servicios","Dienste","Services","الخدمات"],
        "Scheduled tasks" => ["Tareas programadas","Geplante Aufgaben","Tâches planifiées","المهام المجدولة"],
        "User environment" => ["Entorno del usuario","Benutzerumgebung","Environnement utilisateur","بيئة المستخدم"],
        "System environment" => ["Entorno del sistema","Systemumgebung","Environnement système","بيئة النظام"],
        "Windows could not read system references." => ["Windows no pudo leer las referencias del sistema.","Windows konnte die Systemverweise nicht lesen.","Windows n’a pas pu lire les références système.","تعذّرت قراءة مراجع النظام في Windows."],
        "Find missing app targets" => ["Buscar rutas de aplicaciones que faltan","Fehlende App-Ziele finden","Rechercher les cibles d’applications manquantes","البحث عن مسارات التطبيقات المفقودة"],
        "Checks stopped services, scheduled tasks and saved PATH, *_HOME, *_ROOT and *_DIR entries with Windows PowerShell." => ["Comprueba con Windows PowerShell los servicios detenidos, las tareas programadas y las entradas guardadas en PATH, *_HOME, *_ROOT y *_DIR.","Prüft mit Windows PowerShell beendete Dienste, geplante Aufgaben und gespeicherte Einträge in PATH, *_HOME, *_ROOT und *_DIR.","Vérifie les services arrêtés, les tâches planifiées et les entrées enregistrées dans PATH, *_HOME, *_ROOT et *_DIR avec Windows PowerShell.","يفحص الخدمات المتوقفة والمهام المجدولة والمدخلات المحفوظة في PATH و*_HOME و*_ROOT و*_DIR باستخدام Windows PowerShell."],
        "Only local paths under Program Files, ProgramData and AppData are checked. Installed apps can hide shared matches." => ["Solo se comprueban las rutas locales en Program Files, ProgramData y AppData. Se omiten las coincidencias compartidas con aplicaciones instaladas.","Geprüft werden nur lokale Pfade in Program Files, ProgramData und AppData. Mit installierten Apps geteilte Treffer werden ausgeblendet.","Seuls les chemins locaux sous Program Files, ProgramData et AppData sont vérifiés. Les correspondances partagées avec une application installée peuvent être masquées.","يقتصر الفحص على المسارات المحلية ضمن Program Files وProgramData وAppData. قد تُستبعد المسارات المشتركة مع التطبيقات المثبتة."],
        "Check system references" => ["Comprobar referencias del sistema","Systemverweise prüfen","Vérifier les références système","فحص مراجع النظام"],
        "Paths checked" => ["Rutas comprobadas","Geprüfte Pfade","Chemins vérifiés","المسارات المفحوصة"],
        "Missing targets" => ["Destinos ausentes","Fehlende Ziele","Cibles manquantes","الوجهات المفقودة"],
        "Results are incomplete. Some locations could not be checked." => ["Resultados incompletos. No se pudieron comprobar algunas ubicaciones.","Die Ergebnisse sind unvollständig. Einige Orte konnten nicht geprüft werden.","Résultats incomplets. Certains emplacements n’ont pas pu être vérifiés.","النتائج غير مكتملة. تعذّر فحص بعض المواقع."],
        "No missing targets found in the checked paths." => ["No faltan destinos en las rutas comprobadas.","In den geprüften Pfaden fehlen keine Ziele.","Aucune cible manquante dans les chemins vérifiés.","لم يُعثر على وجهات مفقودة ضمن المسارات المفحوصة."],
        "A missing path may be temporary. Check the original app before changing anything in Windows." => ["Una ruta puede faltar temporalmente. Comprueba la aplicación original antes de cambiar algo en Windows.","Ein Pfad kann vorübergehend fehlen. Vor Änderungen an Windows die ursprüngliche App prüfen.","Un chemin peut être temporairement absent. Vérifiez l’application d’origine avant de modifier Windows.","قد يكون المسار مفقودًا مؤقتًا. تحقّق من التطبيق الأصلي قبل إجراء أي تغييرات في Windows."],
        "Incomplete" => ["Incompleto","Unvollständig","Incomplet","غير مكتمل"],
        "Exact app key in a publisher subfolder" => ["Clave exacta de la aplicación en una subcarpeta del editor","Exakter App-Schlüssel in einem Unterordner des Herausgebers","Clé exacte de l’application sous une branche de l’éditeur","مفتاح التطبيق مطابق ضمن فرع الناشر"],
        "Exact app key under an unverified publisher" => ["Clave exacta de la aplicación de un editor sin verificar","Exakter App-Schlüssel unter einem ungeprüften Herausgeber","Clé exacte de l’application sous un éditeur non vérifié","مفتاح التطبيق مطابق ضمن ناشر غير موثّق"],
        _=>return None,
    };
    Some(words[match lang {
        Language::English=>return None,
        Language::Spanish=>0,
        Language::German=>1,
        Language::French=>2,
        Language::Arabic=>3,
    }])
}
