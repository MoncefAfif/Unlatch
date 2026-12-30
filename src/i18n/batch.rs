use super::Language;

#[rustfmt::skip]
pub(super) fn message(key: &str, lang: Language) -> Option<&'static str> {
    let words = match key {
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
