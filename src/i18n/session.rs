use super::Language;

// Translate fixed labels only. Identifiers and user-selected session names
// must remain byte-for-byte as the user entered them.
#[rustfmt::skip]
pub(super) fn message(key:&str, lang:Language)->Option<&'static str>{
    let words=match key {
        "All events" => ["Todos los eventos","Alle Ereignisse","Tous les événements","كل الأحداث"],
        "Changes only" => ["Solo cambios","Nur Änderungen","Modifications seules","التغييرات فقط"],
        "Status" => ["Estado","Status","État","الحالة"],
        "After gap" => ["Tras una interrupción","Nach einer Lücke","Après interruption","بعد انقطاع"],
        "Registry activity" => ["Actividad del registro","Registrierungsaktivität","Activité du registre","نشاط السجل"],
        "Events" => ["Eventos","Ereignisse","Événements","الأحداث"],
        "No matching events" => ["No hay eventos coincidentes","Keine passenden Ereignisse","Aucun événement correspondant","لا توجد أحداث مطابقة"],
        "Timeline unavailable." => ["Cronología no disponible.","Verlauf nicht verfügbar.","Chronologie indisponible.","المخطط الزمني غير متاح."],
        "Exports matching events and full coverage counts." => ["Se exportan los eventos coincidentes y los totales de cobertura.","Exportiert passende Ereignisse und die Gesamtzahlen der Erfassung.","Exporte les événements correspondants et les totaux de couverture.","يصدّر الأحداث المطابقة وإجمالي أعداد التغطية."],
        "All changes" => ["Todos los cambios","Alle Änderungen","Tous les changements","جميع التغييرات"],
        "No matching changes" => ["No hay cambios coincidentes","Keine passenden Änderungen","Aucun changement correspondant","لا توجد تغييرات مطابقة"],
        "Exports include only matching changes. Source totals stay unfiltered." => ["Solo se exportan los cambios coincidentes. Los totales de cada origen no se filtran.","Nur passende Änderungen werden exportiert. Die Gesamtzahlen je Quelle bleiben ungefiltert.","Seuls les changements correspondants sont exportés. Les totaux par source restent inchangés.","يقتصر التصدير على التغييرات المطابقة. تبقى إجماليات كل مصدر دون تصفية."],
        "This removes the selected session and all its readings. Your installed apps and files stay in place." => ["Se borran la sesión seleccionada y todas sus lecturas. Tus aplicaciones y archivos se conservan.","Die ausgewählte Sitzung und alle zugehörigen Aufnahmen werden gelöscht. Installierte Apps und Dateien bleiben erhalten.","La session sélectionnée et tous ses relevés seront supprimés. Vos applications et vos fichiers seront conservés.","ستُحذف الجلسة المحددة وجميع قراءاتها. لن تتغير التطبيقات المثبتة أو الملفات."],
        "Earlier snapshot" => ["Captura anterior", "Frühere Aufnahme", "Capture précédente", "لقطة سابقة"],
        "Recording stopped" => ["Grabación detenida","Aufzeichnung beendet","Enregistrement terminé","انتهى التسجيل"],
        "Missed or partial readings" => ["Lecturas omitidas o parciales","Fehlende oder unvollständige Abfragen","Relevés manquants ou partiels","قراءات مفقودة أو جزئية"],
        "Older events dropped" => ["Eventos antiguos descartados","Verworfene ältere Ereignisse","Anciens événements écartés","أحداث قديمة مستبعدة"],
        "Timeline CSV" => ["Cronología CSV","Verlauf als CSV","Chronologie CSV","المخطط الزمني بصيغة CSV"],
        "Timeline JSON" => ["Cronología JSON","Verlauf als JSON","Chronologie JSON","المخطط الزمني بصيغة JSON"],
        "Exports all retained events." => ["Exporta todos los eventos conservados.","Exportiert alle gespeicherten Ereignisse.","Exporte tous les événements conservés.","يصدّر جميع الأحداث المحتفظ بها."],
        "Saving timeline…" => ["Guardando cronología…","Verlauf wird gespeichert…","Enregistrement de la chronologie…","جارٍ حفظ المخطط الزمني…"],
        "Timeline saved." => ["Cronología guardada.","Verlauf gespeichert.","Chronologie enregistrée.","تم حفظ المخطط الزمني."],
        "Preview timeline" => ["Vista previa de la cronología","Verlaufsvorschau","Aperçu de la chronologie","معاينة المخطط الزمني"],
        "Include event details and paths" => ["Incluir detalles y rutas de eventos","Ereignisdetails und Pfade einschließen","Inclure les détails des événements et les chemins","تضمين تفاصيل الأحداث والمسارات"],
        "App or session name" => ["Nombre de app o sesión","App- oder Sitzungsname","Nom de l’appli ou de la session","اسم التطبيق أو الجلسة"],
        "Reload sessions" => ["Recargar sesiones","Sitzungen neu laden","Recharger les sessions","إعادة تحميل الجلسات"],
        "Compare now adds a reading. Each session keeps the baseline and the last 8 readings. F5 returns to the latest comparison." => ["Comparar ahora añade una lectura. Cada sesión conserva la base y las últimas 8 lecturas. F5 vuelve a la última comparación.","Jetzt vergleichen fügt eine Aufnahme hinzu. Jede Sitzung behält den Ausgangsstand und die letzten 8 Aufnahmen. F5 zeigt den neuesten Vergleich.","Comparer maintenant ajoute un relevé. Chaque session garde le relevé initial et les 8 derniers. F5 affiche la dernière comparaison.","تضيف المقارنة الآن قراءة جديدة. تحتفظ كل جلسة باللقطة الأولية وآخر 8 قراءات. اضغط F5 للعودة إلى أحدث مقارنة."],
        "This snapshot changed. Reload it before clearing." => ["La captura cambió. Vuelve a cargarla antes de borrarla.","Die Aufnahme wurde geändert. Vor dem Löschen neu laden.","La capture a changé. Rechargez-la avant de l’effacer.","تغيرت اللقطة. أعد تحميلها قبل مسحها."],
        "This session changed in another window. Reload sessions and review it again." => ["Esta sesión cambió en otra ventana. Recarga las sesiones y vuelve a revisarla.","Diese Sitzung wurde in einem anderen Fenster geändert. Sitzungen neu laden und erneut prüfen.","Cette session a changé dans une autre fenêtre. Rechargez les sessions et vérifiez-la à nouveau.","تغيّرت هذه الجلسة في نافذة أخرى. أعد تحميل الجلسات وراجعها من جديد."],
        "All 12 sessions are in use. Clear a saved snapshot first." => ["Las 12 sesiones están en uso. Borra una captura antes de continuar.","Alle 12 Sitzungen sind belegt. Zuerst eine Aufnahme löschen.","Les 12 sessions sont utilisées. Effacez d’abord une capture.","جميع الجلسات الاثنتي عشرة مستخدمة. امسح لقطة محفوظة أولاً."],
        "Choose a different session name (up to 48 characters)." => ["Elige otro nombre de sesión (hasta 48 caracteres).","Anderen Sitzungsnamen wählen (maximal 48 Zeichen).","Choisissez un autre nom de session (48 caractères maximum).","اختر اسم جلسة مختلفًا (حتى 48 حرفًا)."],
        "Invalid saved installation sessions." => ["Sesiones de instalación guardadas no válidas.","Ungültige gespeicherte Installationssitzungen.","Sessions d’installation enregistrées non valides.","جلسات التثبيت المحفوظة غير صالحة."],
        "Installation sessions exceed 32 MiB. Clear an older snapshot and try again." => ["Las sesiones superan 32 MiB. Borra una captura anterior y vuelve a intentarlo.","Sitzungen überschreiten 32 MiB. Ältere Aufnahme löschen und erneut versuchen.","Les sessions dépassent 32 Mio. Effacez une ancienne capture et réessayez.","تتجاوز الجلسات 32 ميبيبايت. امسح لقطة قديمة وحاول مجددًا."],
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
