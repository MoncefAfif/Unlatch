use super::Language;

#[rustfmt::skip]
pub(super) fn message(key: &str, lang: Language) -> Option<&'static str> {
    let words = match key {
        "Eligible size" => ["Tamaño apto","Verschiebbare Größe","Taille admissible","الحجم المؤهل"],
        "Selected folders with personal file hints" => ["Carpetas seleccionadas con indicios de archivos personales","Ausgewählte Ordner mit Hinweisen auf persönliche Dateien","Dossiers sélectionnés pouvant contenir des fichiers personnels","مجلدات محددة قد تحتوي على ملفات شخصية"],
        "Search exclusions" => ["Buscar exclusiones","Ausnahmen suchen","Rechercher des exclusions","البحث في الاستثناءات"],
        "Remove protection for this path?" => ["¿Quitar la protección de esta ruta?","Schutz für diesen Pfad entfernen?","Retirer la protection de ce chemin ?","هل تريد إزالة الحماية عن هذا المسار؟"],
        "Unlock an app before protecting another." => ["Desbloquea una aplicación antes de proteger otra.","Eine App entsperren, bevor eine weitere geschützt wird.","Déverrouillez une application avant d’en protéger une autre.","ألغ قفل تطبيق قبل حماية تطبيق آخر."],
        "Could not forget batch results." => ["No se pudieron borrar los resultados del lote.", "Stapelergebnisse konnten nicht gelöscht werden.", "Impossible d’effacer les résultats du lot.", "تعذر مسح نتائج الدفعة."],
        "Retry saving results" => ["Volver a guardar los resultados", "Ergebnisse erneut speichern", "Réessayer d’enregistrer les résultats", "إعادة محاولة حفظ النتائج"],
        "Search by app, publisher or ID" => ["Buscar por aplicación, editor o ID", "Nach App, Herausgeber oder ID suchen", "Rechercher par application, éditeur ou ID", "البحث بالتطبيق أو الناشر أو المعرّف"],
        "Issues" => ["Problemas", "Probleme", "Problèmes", "مشكلات"],
        "Forget all results, including hidden apps?" => ["¿Olvidar todos los resultados, incluidas las aplicaciones ocultas?", "Alle Ergebnisse löschen, auch für ausgeblendete Apps?", "Effacer tous les résultats, y compris ceux des applications masquées ?", "هل تريد مسح كل النتائج، بما فيها نتائج التطبيقات المخفية؟"],
        "The latest batch results are encrypted for this Windows account. Starting a new queue replaces them." => ["Se cifran los últimos resultados para esta cuenta de Windows. Una nueva cola los sustituirá.", "Die letzten Stapelergebnisse sind für dieses Windows-Konto verschlüsselt. Eine neue Warteschlange ersetzt sie.", "Les derniers résultats sont chiffrés pour ce compte Windows. Une nouvelle file d’attente les remplace.", "تُشفّر نتائج الدفعة الأخيرة لحساب Windows هذا. عند بدء قائمة جديدة تُستبدل هذه النتائج."],
        "Could not save batch results." => ["No se pudieron guardar los resultados del lote.", "Stapelergebnisse konnten nicht gespeichert werden.", "Impossible d’enregistrer les résultats du lot.", "تعذر حفظ نتائج الدفعة."],
        "Invalid saved batch results." => ["Los resultados del lote guardado no son válidos.", "Die gespeicherten Stapelergebnisse sind ungültig.", "Les résultats enregistrés du lot sont invalides.", "نتائج الدفعة المحفوظة غير صالحة."],
        "Batch results changed in another window. Reopen Unlatch." => ["Los resultados cambiaron en otra ventana. Vuelve a abrir Unlatch.", "Die Ergebnisse wurden in einem anderen Fenster geändert. Unlatch erneut öffnen.", "Les résultats ont changé dans une autre fenêtre. Rouvrez Unlatch.", "تغيرت نتائج الدفعة في نافذة أخرى. أعد فتح Unlatch."],
        "Forget batch results" => ["Olvidar resultados del lote", "Stapelergebnisse löschen", "Effacer les résultats du lot", "مسح نتائج الدفعة"],
        "Pending scans and backups will be kept." => ["Los análisis pendientes y las copias de seguridad se conservarán.", "Ausstehende Scans und Sicherungen bleiben erhalten.", "Les analyses en attente et les sauvegardes seront conservées.", "سيتم الاحتفاظ بالفحوصات المعلقة والنسخ الاحتياطية."],
        "Confirm" => ["Confirmar", "Bestätigen", "Confirmer", "تأكيد"],
        "Batch cleanup review" => ["Revisar limpieza por lotes", "Stapelbereinigung prüfen", "Vérifier le nettoyage par lot", "مراجعة التنظيف الجماعي"],
        "View batch results" => ["Ver resultados del lote", "Stapelergebnisse anzeigen", "Voir les résultats du lot", "عرض نتائج الدفعة"],
        "Latest scans by app. Scan again before choosing what to move. Nothing is selected automatically." => ["Últimos análisis por aplicación. Vuelve a analizar antes de elegir qué mover. Nada se selecciona automáticamente.", "Letzte Suche je App. Vor der Auswahl erneut suchen. Nichts wird automatisch ausgewählt.", "Dernières analyses par application. Relancez l’analyse avant de choisir les éléments à déplacer. Rien n’est présélectionné.", "آخر فحص لكل تطبيق. أعد الفحص قبل اختيار ما تريد نقله. لا يتم تحديد أي شيء تلقائيا."],
        "Skipped" => ["Omitido", "Übersprungen", "Ignoré", "تم التخطي"],
        "Kept by default" => ["Se conserva por defecto", "Standardmäßig behalten", "Conservé par défaut", "يحتفظ به افتراضيا"],
        "Scan and review" => ["Analizar y revisar", "Suchen und prüfen", "Analyser et vérifier", "فحص ومراجعة"],
        _ => return None,
    };
    Some(words[match lang {
        Language::Spanish => 0,
        Language::German => 1,
        Language::French => 2,
        Language::Arabic => 3,
        Language::English => return None,
    }])
}
