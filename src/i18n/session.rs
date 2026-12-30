use super::Language;

// Translate fixed labels only. Identifiers and user-selected session names
// must remain byte-for-byte as the user entered them.
#[rustfmt::skip]
pub(super) fn message(key:&str, lang:Language)->Option<&'static str>{
    let words=match key {
        "This removes the selected session and both readings. Your installed apps and files stay in place." => ["Se borran la sesión seleccionada y ambas lecturas. Tus aplicaciones y archivos se conservan.","Die ausgewählte Sitzung und beide Aufnahmen werden gelöscht. Installierte Apps und Dateien bleiben erhalten.","La session sélectionnée et les deux relevés seront supprimés. Vos applications et vos fichiers seront conservés.","ستُحذف الجلسة المحددة والقراءتان. لن تتغير التطبيقات المثبتة أو الملفات."],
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
        "New session name" => ["Nombre de la nueva sesión","Neuer Sitzungsname","Nom de la nouvelle session","اسم الجلسة الجديدة"],
        "Reload sessions" => ["Recargar sesiones","Sitzungen neu laden","Recharger les sessions","إعادة تحميل الجلسات"],
        "Compare now replaces this session’s After reading. F5 reloads saved sessions." => ["Comparar ahora sustituye la lectura posterior de esta sesión. F5 recarga las sesiones guardadas.","Jetzt vergleichen ersetzt die Nachher-Aufnahme dieser Sitzung. F5 lädt gespeicherte Sitzungen neu.","Comparer maintenant remplace le relevé Après de cette session. F5 recharge les sessions enregistrées.","المقارنة الآن تستبدل القراءة اللاحقة لهذه الجلسة. يعيد F5 تحميل الجلسات المحفوظة."],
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
