use super::Language;

#[rustfmt::skip]
pub(super) fn message(key: &str, lang: Language) -> Option<&'static str> {
    let words = match key {
        "Filters" => ["Filtros","Filter","Filtres","عوامل التصفية"],
        "1 GB or larger" => ["1 GB o más","Mindestens 1 GB","1 Go ou plus","1 غيغابايت أو أكثر"],
        "Unknown size" => ["Tamaño desconocido","Größe unbekannt","Taille inconnue","حجم غير معروف"],
        "Missing version" => ["Sin versión","Version fehlt","Version manquante","الإصدار مفقود"],
        "Missing install path" => ["Sin ruta de instalación","Installationspfad fehlt","Chemin d’installation manquant","مسار التثبيت مفقود"],
        "Missing install date" => ["Sin fecha de instalación","Installationsdatum fehlt","Date d’installation manquante","تاريخ التثبيت مفقود"],
        "All actions" => ["Todas las acciones","Alle Aktionen","Toutes les actions","كل الإجراءات"],
        "Report rows" => ["Filas del informe","Berichtszeilen","Lignes du rapport","صفوف التقرير"],
        "This clears every action, including hidden results." => ["Se borrarán todas las acciones, incluidos los resultados ocultos.","Alle Aktionen werden gelöscht, auch ausgeblendete Ergebnisse.","Toutes les actions seront effacées, y compris les résultats masqués.","سيؤدي هذا إلى مسح جميع الإجراءات بما فيها النتائج المخفية."],
        "Some selected apps changed or are unavailable. Review the remaining queue." => ["Algunas aplicaciones seleccionadas cambiaron o ya no están disponibles. Revisa la cola restante.","Einige ausgewählte Apps wurden geändert oder sind nicht verfügbar. Verbleibende Warteschlange prüfen.","Certaines applications sélectionnées ont changé ou sont indisponibles. Vérifiez la file restante.","تغيرت بعض التطبيقات المحددة أو لم تعد متاحة. راجع القائمة المتبقية."],
        "Show all matching apps" => ["Mostrar todas las coincidencias","Alle passenden Apps anzeigen","Afficher toutes les applications trouvées","عرض كل التطبيقات المطابقة"],
        "Combine words or use quotes for a phrase." => ["Combina palabras o usa comillas para una frase.","Wörter kombinieren oder eine Wortgruppe in Anführungszeichen setzen.","Combinez des mots ou encadrez une expression de guillemets.","اجمع كلمات أو استخدم علامات الاقتباس لعبارة كاملة."],
        "Try combining a name, publisher and version, or use size:>=1GB." => ["Combina nombre, editor y versión o usa size:>=1GB.","Name, Herausgeber und Version kombinieren oder size:>=1GB verwenden.","Combinez nom, éditeur et version ou utilisez size:>=1GB.","اجمع بين الاسم والناشر والإصدار أو استخدم size:>=1GB."],
        "Matches with a reported size" => ["Resultados con tamaño conocido","Treffer mit Größenangabe","Résultats avec taille déclarée","نتائج ذات حجم معلن"],
        "Matching groups" => ["Grupos encontrados","Passende Gruppen","Groupes trouvés","المجموعات المطابقة"],
        "No matching items." => ["No hay coincidencias.","Keine Treffer.","Aucun résultat.","لا توجد عناصر مطابقة."],
        "Search folders" => ["Buscar carpetas","Ordner suchen","Rechercher des dossiers","البحث في المجلدات"],
        "No matches. Try an app, publisher or page." => ["Sin resultados. Prueba una aplicación, un editor o una página.","Keine Treffer. Nach App, Herausgeber oder Seite suchen.","Aucun résultat. Essayez une application, un éditeur ou une page.","لا توجد نتائج. ابحث عن تطبيق أو ناشر أو صفحة."],
        "↑ ↓  Navigate     Enter  Open     Esc  Close" => ["↑ ↓  Navegar     Enter  Abrir     Esc  Cerrar","↑ ↓  Navigieren     Enter  Öffnen     Esc  Schließen","↑ ↓  Parcourir     Entrée  Ouvrir     Échap  Fermer","↑ ↓  تنقل     Enter  فتح     Esc  إغلاق"],
        "Clear search and filters" => ["Borrar búsqueda y filtros","Suche und Filter löschen","Effacer la recherche et les filtres","مسح البحث وعوامل التصفية"],
        "Press F5 to read installed apps again." => ["Pulsa F5 para volver a cargar las aplicaciones instaladas.","F5 lädt die installierten Apps erneut.","Appuyez sur F5 pour relire la liste des applications installées.","اضغط على F5 لإعادة قراءة التطبيقات المثبتة."],
        "No installed apps reported a size." => ["Ninguna aplicación instalada indica su tamaño.","Keine installierte App meldet eine Größe.","Aucune application installée ne précise sa taille.","لم تحدد التطبيقات المثبتة أحجامها."],
        "Scanned folders" => ["Carpetas analizadas","Geprüfte Ordner","Dossiers analysés","المجلدات المفحوصة"],
        "Recovery by app" => ["Recuperación por aplicación","Sicherungen nach App","Récupération par application","الاستعادة حسب التطبيق"],
        "Included caches" => ["Cachés incluidas","Enthaltene Caches","Caches inclus","ذاكرات التخزين المؤقت المضمنة"],
        "Run a leftover scan to see folder sizes here." => ["Analiza los restos para ver los tamaños de las carpetas.","Nach Resten suchen, um hier Ordnergrößen zu sehen.","Recherchez les résidus pour afficher la taille des dossiers.","افحص البقايا لعرض أحجام المجلدات هنا."],
        "Select a row to review the scan. Green shows caches inside each folder." => ["Selecciona una fila para revisar el análisis. El verde muestra las cachés de cada carpeta.","Zeile auswählen, um die Suche zu prüfen. Grün zeigt die Caches im jeweiligen Ordner.","Choisissez une ligne pour revoir l’analyse. Le vert indique les caches de chaque dossier.","اختر صفا لمراجعة الفحص. يظهر التخزين المؤقت داخل كل مجلد باللون الأخضر."],
        "Select an app to review its backups. Folder sizes exclude registry backups." => ["Selecciona una aplicación para ver sus copias. El tamaño excluye las copias del registro.","Eine App zeigt ihre Sicherungen. Ordnergrößen enthalten keine Registrierungssicherungen.","Choisissez une application pour voir ses sauvegardes. Les tailles excluent les sauvegardes du registre.","اختر تطبيقا لمراجعة نسخه الاحتياطية. لا تشمل الأحجام نسخ السجل."],
        "Last leftover scan" => ["Último análisis de restos","Letzte Suche nach Resten","Dernière analyse des résidus","آخر فحص للبقايا"],
        "Refresh the leftover scan to update these sizes." => ["Repite el análisis de restos para actualizar los tamaños.","Erneut nach Resten suchen, um die Größen zu aktualisieren.","Relancez la recherche de résidus pour actualiser les tailles.","أعد فحص البقايا لتحديث هذه الأحجام."],
        "Edit the details below. Remove personal information before sharing. Nothing is sent automatically." => ["Edita los detalles y quita los datos personales antes de compartir. No se envía nada automáticamente.","Details bearbeiten und persönliche Daten vor dem Teilen entfernen. Es wird nichts automatisch gesendet.","Modifiez les détails et retirez les données personnelles avant le partage. Aucun envoi automatique.","عدّل التفاصيل واحذف المعلومات الشخصية قبل المشاركة. لا يتم إرسال أي شيء تلقائيا."],
        "Simulation only. The vendor may change or keep these items. Review the uninstaller to continue." => ["Solo simulación. El proveedor puede cambiar o conservar estos elementos. Revisa el desinstalador para seguir.","Nur Simulation. Der Anbieter kann diese Elemente ändern oder behalten. Vor dem Fortfahren die Deinstallation prüfen.","Simulation uniquement. L’éditeur peut modifier ou conserver ces éléments. Vérifiez le programme de désinstallation pour continuer.","محاكاة فقط. قد يغير الناشر هذه العناصر أو يحتفظ بها. راجع أداة الإزالة للمتابعة."],
        "No folder matches in this scan." => ["Este análisis no encontró carpetas.","Keine passenden Ordner bei dieser Suche.","Aucun dossier trouvé pour cette analyse.","لم يعثر الفحص على مجلدات مطابقة."],
        "No quarantined folders." => ["No hay carpetas en cuarentena.","Keine Ordner in Quarantäne.","Aucun dossier en quarantaine.","لا توجد مجلدات معزولة."],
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
