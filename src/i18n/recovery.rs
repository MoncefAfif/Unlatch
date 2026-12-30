use super::Language;

pub(super) fn message(key: &str, language: Language) -> Option<&'static str> {
    let labels = match key {
        "Restore to new folder" => [
            "Restaurer dans un nouveau dossier",
            "استعادة إلى مجلد جديد",
            "Restaurar en una carpeta nueva",
            "In neuem Ordner wiederherstellen",
        ],
        "Open restored folder" => [
            "Ouvrir le dossier restauré",
            "فتح المجلد المستعاد",
            "Abrir la carpeta restaurada",
            "Wiederhergestellten Ordner öffnen",
        ],
        "Preview files and check the destination before restoring." => [
            "Prévisualisez les fichiers et vérifiez la destination avant la restauration.",
            "عاين الملفات وتحقق من الوجهة قبل الاستعادة.",
            "Revisa los archivos y comprueba el destino antes de restaurar.",
            "Dateivorschau und Ziel vor der Wiederherstellung prüfen.",
        ],
        "Names and sizes only. Restoring moves the entire folder out of quarantine." => [
            "Noms et tailles uniquement. La restauration sort le dossier entier de la quarantaine.",
            "تظهر الأسماء والأحجام فقط. تنقل الاستعادة المجلد بالكامل خارج العزل.",
            "Solo nombres y tamaños. La restauración mueve toda la carpeta fuera de la cuarentena.",
            "Nur Namen und Größen. Bei der Wiederherstellung verlässt der gesamte Ordner die Quarantäne.",
        ],
        "Checking backup contents and destination…" => [
            "Vérification du contenu de la sauvegarde et de la destination…",
            "جار التحقق من محتوى النسخة الاحتياطية والوجهة…",
            "Comprobando el contenido de la copia y el destino…",
            "Sicherungsinhalt und Ziel werden geprüft…",
        ],
        "Restoring to a new folder…" => [
            "Restauration dans un nouveau dossier…",
            "جار الاستعادة إلى مجلد جديد…",
            "Restaurando en una carpeta nueva…",
            "Wiederherstellung in einem neuen Ordner…",
        ],
        "Original location unavailable." => [
            "Emplacement d’origine indisponible.",
            "الموقع الأصلي غير متاح.",
            "La ubicación original no está disponible.",
            "Der ursprüngliche Speicherort ist nicht verfügbar.",
        ],
        "The destination already exists. Nothing was overwritten." => [
            "La destination existe déjà. Aucun fichier n’a été écrasé.",
            "الوجهة موجودة بالفعل. لم يتم استبدال أي ملف.",
            "El destino ya existe. No se sobrescribió nada.",
            "Das Ziel existiert bereits. Es wurde nichts überschrieben.",
        ],
        "Restore to a new folder without merging or overwriting files" => [
            "Restaurer dans un nouveau dossier sans fusionner ni écraser les fichiers",
            "استعادة إلى مجلد جديد دون دمج الملفات أو استبدالها",
            "Restaurar en una carpeta nueva sin combinar ni sobrescribir archivos",
            "In neuem Ordner wiederherstellen, ohne Dateien zusammenzuführen oder zu überschreiben",
        ],
        "Original location available. Restore will stop if another item appears there." => [
            "L’emplacement d’origine est libre. La restauration s’arrêtera si un élément y apparaît.",
            "الموقع الأصلي متاح. ستتوقف الاستعادة إذا ظهر عنصر آخر هناك.",
            "La ubicación original está libre. La restauración se detendrá si aparece otro elemento allí.",
            "Der ursprüngliche Speicherort ist frei. Bei einem neuen Eintrag dort stoppt die Wiederherstellung.",
        ],
        "Preview unavailable. Review the folder again." => [
            "Aperçu indisponible. Vérifiez à nouveau le dossier.",
            "المعاينة غير متاحة. راجع المجلد مرة أخرى.",
            "Vista previa no disponible. Revisa de nuevo la carpeta.",
            "Vorschau nicht verfügbar. Prüfen Sie den Ordner erneut.",
        ],
        _ => return None,
    };
    Some(
        labels[match language {
            Language::French => 0,
            Language::Arabic => 1,
            Language::Spanish => 2,
            Language::German => 3,
            Language::English => return None,
        }],
    )
}
