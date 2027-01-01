use super::Language;

pub(super) fn message(key: &str, language: Language) -> Option<&'static str> {
    let labels = match key {
        "Undo last cleanup" => [
            "Annuler le dernier nettoyage",
            "التراجع عن آخر تنظيف",
            "Deshacer la última limpieza",
            "Letzte Bereinigung rückgängig machen",
        ],
        "Only available backups can be restored. This cannot reinstall apps or recover permanently deleted data." => {
            [
                "Seules les sauvegardes disponibles sont restaurées. Cette opération ne réinstalle pas les applications et ne récupère pas les données supprimées définitivement.",
                "يمكن استعادة النسخ المتاحة فقط. لا يمكن إعادة تثبيت التطبيقات أو استعادة البيانات المحذوفة نهائياً.",
                "Solo se pueden restaurar las copias disponibles. Esto no reinstala aplicaciones ni recupera datos eliminados permanentemente.",
                "Nur verfügbare Sicherungen können wiederhergestellt werden. Apps werden nicht neu installiert und endgültig gelöschte Daten bleiben gelöscht.",
            ]
        }
        "Cleanup sessions" => [
            "Sessions de nettoyage",
            "جلسات التنظيف",
            "Sesiones de limpieza",
            "Bereinigungssitzungen",
        ],
        "Older backups without a session are listed separately." => [
            "Les anciennes sauvegardes sans session sont affichées séparément.",
            "تظهر النسخ القديمة التي بلا جلسة بشكل منفصل.",
            "Las copias antiguas sin sesión se muestran por separado.",
            "Ältere Sicherungen ohne Sitzung werden separat aufgeführt.",
        ],
        "Review session" => [
            "Vérifier la session",
            "مراجعة الجلسة",
            "Revisar sesión",
            "Sitzung prüfen",
        ],
        "Choose separate backups under Restore by app." => [
            "Sélectionnez des sauvegardes individuelles sous Restaurer par application.",
            "اختر نسخاً منفردة من الاستعادة حسب التطبيق.",
            "Elige copias individuales en Restaurar por aplicación.",
            "Wählen Sie einzelne Sicherungen unter Nach App wiederherstellen.",
        ],
        "Check backups" => [
            "Contrôler les sauvegardes",
            "فحص النسخ الاحتياطية",
            "Comprobar copias",
            "Sicherungen prüfen",
        ],
        "Check every backup and destination before choosing what to restore. This check makes no changes." => {
            [
                "Contrôlez les sauvegardes et destinations avant de choisir les éléments à restaurer. Ce contrôle ne modifie rien.",
                "افحص كل نسخة ووجهتها قبل اختيار ما تريد استعادته. لا يغير الفحص أي شيء.",
                "Comprueba cada copia y destino antes de elegir qué restaurar. La comprobación no realiza cambios.",
                "Prüfen Sie alle Sicherungen und Ziele vor der Auswahl. Die Prüfung nimmt keine Änderungen vor.",
            ]
        }
        "Unchecked items will be skipped. All selected backups and destinations are checked again before restoring." => {
            [
                "Les éléments décochés seront ignorés. Les sauvegardes choisies et leurs destinations seront revérifiées avant restauration.",
                "سيتم تخطي العناصر غير المحددة. يعاد فحص النسخ المحددة ووجهاتها قبل الاستعادة.",
                "Se omitirán los elementos sin marcar. Se volverán a comprobar las copias seleccionadas y sus destinos antes de restaurar.",
                "Nicht ausgewählte Einträge werden übersprungen. Alle ausgewählten Sicherungen und Ziele werden vor dem Wiederherstellen erneut geprüft.",
            ]
        }
        "Restore to original location" => [
            "Restaurer à l’emplacement d’origine",
            "استعادة إلى الموقع الأصلي",
            "Restaurar en la ubicación original",
            "Am ursprünglichen Ort wiederherstellen",
        ],
        "Review files" => [
            "Vérifier les fichiers",
            "مراجعة الملفات",
            "Revisar archivos",
            "Dateien prüfen",
        ],
        "Recover selected files?" => [
            "Récupérer les fichiers sélectionnés ?",
            "هل تريد استعادة الملفات المحددة؟",
            "¿Recuperar los archivos seleccionados?",
            "Ausgewählte Dateien wiederherstellen?",
        ],
        "Each file goes into a separate numbered folder. The backup stays in Recovery." => [
            "Chaque fichier est copié dans un dossier numéroté distinct. La sauvegarde reste disponible.",
            "ينسخ كل ملف إلى مجلد مرقم مستقل. تبقى النسخة متاحة في الاستعادة.",
            "Cada archivo se copia en una carpeta numerada independiente. La copia de seguridad permanece en Recuperación.",
            "Jede Datei wird in einen eigenen nummerierten Ordner kopiert. Die Sicherung bleibt unter Wiederherstellung erhalten.",
        ],
        "Copy files" => [
            "Copier les fichiers",
            "نسخ الملفات",
            "Copiar archivos",
            "Dateien kopieren",
        ],
        "Copying and verifying selected files…" => [
            "Copie et vérification des fichiers sélectionnés…",
            "جارٍ نسخ الملفات المحددة والتحقق منها…",
            "Copiando y verificando los archivos seleccionados…",
            "Ausgewählte Dateien werden kopiert und geprüft…",
        ],
        "All backups" => [
            "Toutes les sauvegardes",
            "كل النسخ الاحتياطية",
            "Todas las copias",
            "Alle Sicherungen",
        ],
        "Folders" => ["Dossiers", "المجلدات", "Carpetas", "Ordner"],
        "Changing filters clears hidden selections." => [
            "Changer les filtres désélectionne les éléments masqués.",
            "يؤدي تغيير عوامل التصفية إلى إلغاء تحديد العناصر المخفية.",
            "Cambiar los filtros desmarca los elementos ocultos.",
            "Beim Filtern wird die Auswahl ausgeblendeter Einträge aufgehoben.",
        ],
        "Recover a file" => [
            "Récupérer un fichier",
            "استعادة ملف",
            "Recuperar un archivo",
            "Datei wiederherstellen",
        ],
        "Search by filename or path" => [
            "Rechercher par nom de fichier ou chemin",
            "البحث باسم الملف أو مساره",
            "Buscar por nombre de archivo o ruta",
            "Nach Dateiname oder Pfad suchen",
        ],
        "Files" => ["Fichiers", "الملفات", "Archivos", "Dateien"],
        "By path" => ["Par chemin", "حسب المسار", "Por ruta", "Nach Pfad"],
        "Clear search" => [
            "Effacer la recherche",
            "مسح البحث",
            "Borrar búsqueda",
            "Suche löschen",
        ],
        "No files available for individual recovery." => [
            "Aucun fichier ne peut être récupéré séparément.",
            "لا توجد ملفات يمكن استعادتها بشكل منفرد.",
            "No hay archivos disponibles para recuperar por separado.",
            "Keine Dateien für die Einzelwiederherstellung verfügbar.",
        ],
        "This destination overlaps a selected backup." => [
            "Cette destination chevauche celle d’une sauvegarde sélectionnée.",
            "تتداخل هذه الوجهة مع وجهة نسخة احتياطية محددة.",
            "Este destino se solapa con el de una copia seleccionada.",
            "Dieses Ziel überschneidet sich mit dem einer ausgewählten Sicherung.",
        ],
        "Unsupported names skipped" => [
            "Noms non pris en charge ignorés",
            "تم تخطي الأسماء غير المدعومة",
            "Nombres no admitidos omitidos",
            "Nicht unterstützte Namen übersprungen",
        ],
        "No matching files." => [
            "Aucun fichier correspondant.",
            "لا توجد ملفات مطابقة.",
            "No hay archivos coincidentes.",
            "Keine passenden Dateien.",
        ],
        "Recover this file?" => [
            "Récupérer ce fichier ?",
            "هل تريد استعادة هذا الملف؟",
            "¿Recuperar este archivo?",
            "Diese Datei wiederherstellen?",
        ],
        "Copy to" => ["Copier vers", "نسخ إلى", "Copiar en", "Kopieren nach"],
        "The entire backup stays in Recovery. No existing files will be replaced." => [
            "La sauvegarde complète reste dans Récupération. Aucun fichier existant ne sera remplacé.",
            "تبقى النسخة الاحتياطية كاملة في قسم الاستعادة. لن يتم استبدال أي ملف موجود.",
            "La copia de seguridad completa permanece en Recuperación. No se reemplazará ningún archivo existente.",
            "Die vollständige Sicherung bleibt in der Wiederherstellung. Vorhandene Dateien bleiben unverändert.",
        ],
        "Choose another file" => [
            "Choisir un autre fichier",
            "اختيار ملف آخر",
            "Elegir otro archivo",
            "Andere Datei auswählen",
        ],
        "Copy file" => [
            "Copier le fichier",
            "نسخ الملف",
            "Copiar archivo",
            "Datei kopieren",
        ],
        "Copying and verifying the file…" => [
            "Copie et vérification du fichier…",
            "جار نسخ الملف والتحقق منه…",
            "Copiando y verificando el archivo…",
            "Datei wird kopiert und geprüft…",
        ],
        "File recovery requires a backup with a saved checksum." => [
            "La récupération d’un fichier nécessite une sauvegarde avec une somme de contrôle enregistrée.",
            "تتطلب استعادة الملف نسخة احتياطية مع قيمة تحقق محفوظة.",
            "Para recuperar un archivo se requiere una copia de seguridad con una suma de comprobación guardada.",
            "Die Dateiwiederherstellung erfordert eine Sicherung mit gespeicherter Prüfsumme.",
        ],
        "The file list exceeds 32 MiB of path names. Review the whole folder instead." => [
            "Les chemins de la liste dépassent 32 Mio. Examinez le dossier entier.",
            "تجاوز حجم مسارات الملفات 32 ميبي بايت. راجع المجلد بأكمله.",
            "Las rutas de la lista superan los 32 MiB. Revisa la carpeta completa.",
            "Die Pfadnamen belegen mehr als 32 MiB. Prüfen Sie den gesamten Ordner.",
        ],
        "Choose a file again." => [
            "Sélectionnez à nouveau un fichier.",
            "اختر ملفًا مرة أخرى.",
            "Vuelve a elegir un archivo.",
            "Wählen Sie die Datei erneut aus.",
        ],
        "Invalid file recovery request." => [
            "Demande de récupération de fichier non valide.",
            "طلب استعادة الملف غير صالح.",
            "Solicitud de recuperación de archivo no válida.",
            "Ungültige Anforderung zur Dateiwiederherstellung.",
        ],
        "The copy failed verification. The backup is unchanged." => [
            "La vérification de la copie a échoué. La sauvegarde est intacte.",
            "فشل التحقق من الملف المنسوخ. لم تتغير النسخة الاحتياطية.",
            "La verificación de la copia falló. La copia de seguridad sigue intacta.",
            "Die Überprüfung der Kopie ist fehlgeschlagen. Die Sicherung bleibt unverändert.",
        ],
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
