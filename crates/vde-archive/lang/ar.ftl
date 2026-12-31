app-name = الأرشيف
app-about = يفتح الأرشيفات ويفك ضغطها وينشئها

unpack = فك الضغط
unpack-all = فك ضغط الكل
unpack-chosen =
    { $count ->
        [zero] فك ضغط { $count } ملف
        [one] فك ضغط ملف واحد
        [two] فك ضغط ملفين
        [few] فك ضغط { $count } ملفات
        [many] فك ضغط { $count } ملفًا
       *[other] فك ضغط { $count } ملف
    }
look-inside = استعراض
change = تغيير
to = إلى
show-in-files = إظهار في الملفات
pack = ضغط
open-archive = فتح أرشيف
back-to-card = العودة إلى البطاقة

facts-packed-unpacked =
    { $count ->
        [zero] { $count } ملف · { $packed } مضغوط · { $unpacked } مفكوك
        [one] ملف واحد · { $packed } مضغوط · { $unpacked } مفكوك
        [two] ملفان · { $packed } مضغوط · { $unpacked } مفكوك
        [few] { $count } ملفات · { $packed } مضغوط · { $unpacked } مفكوك
        [many] { $count } ملفًا · { $packed } مضغوط · { $unpacked } مفكوك
       *[other] { $count } ملف · { $packed } مضغوط · { $unpacked } مفكوك
    }
facts-saved =
    { $count ->
        [zero] { $count } ملف · { $packed } مضغوط · { $unpacked } مفكوك · توفير { $share }٪
        [one] ملف واحد · { $packed } مضغوط · { $unpacked } مفكوك · توفير { $share }٪
        [two] ملفان · { $packed } مضغوط · { $unpacked } مفكوك · توفير { $share }٪
        [few] { $count } ملفات · { $packed } مضغوط · { $unpacked } مفكوك · توفير { $share }٪
        [many] { $count } ملفًا · { $packed } مضغوط · { $unpacked } مفكوك · توفير { $share }٪
       *[other] { $count } ملف · { $packed } مضغوط · { $unpacked } مفكوك · توفير { $share }٪
    }
facts-unpacked =
    { $count ->
        [zero] { $count } ملف · { $unpacked } مفكوك
        [one] ملف واحد · { $unpacked } مفكوك
        [two] ملفان · { $unpacked } مفكوك
        [few] { $count } ملفات · { $unpacked } مفكوك
        [many] { $count } ملفًا · { $unpacked } مفكوك
       *[other] { $count } ملف · { $unpacked } مفكوك
    }
facts-reading =
    { $count ->
        [zero] جارٍ القراءة · { $count } ملف حتى الآن
        [one] جارٍ القراءة · ملف واحد حتى الآن
        [two] جارٍ القراءة · ملفان حتى الآن
        [few] جارٍ القراءة · { $count } ملفات حتى الآن
        [many] جارٍ القراءة · { $count } ملفًا حتى الآن
       *[other] جارٍ القراءة · { $count } ملف حتى الآن
    }
facts-locked = أرشيف { $kind } مقفل · { $size }
facts-kind = أرشيف { $kind } · { $size }

one-folder = مجلد واحد، { $name }
one-file = ملف واحد، { $name }
many-files-one-folder =
    { $count ->
        [zero] { $count } ملف، توضع في مجلد جديد واحد
        [one] ملف واحد، يوضع في مجلد جديد واحد
        [two] ملفان، يوضعان في مجلد جديد واحد
        [few] { $count } ملفات، توضع في مجلد جديد واحد
        [many] { $count } ملفًا، توضع في مجلد جديد واحد
       *[other] { $count } ملف، توضع في مجلد جديد واحد
    }
empty-archive = هذا الأرشيف فارغ

kind-photos =
    { $count ->
        [zero] { $count } صورة
        [one] صورة واحدة
        [two] صورتان
        [few] { $count } صور
        [many] { $count } صورة
       *[other] { $count } صورة
    }
kind-films =
    { $count ->
        [zero] { $count } فيديو
        [one] فيديو واحد
        [two] فيديوهان
        [few] { $count } فيديوهات
        [many] { $count } فيديو
       *[other] { $count } فيديو
    }
kind-music =
    { $count ->
        [zero] { $count } ملف صوتي
        [one] ملف صوتي واحد
        [two] ملفان صوتيان
        [few] { $count } ملفات صوتية
        [many] { $count } ملفًا صوتيًا
       *[other] { $count } ملف صوتي
    }
kind-documents =
    { $count ->
        [zero] { $count } مستند
        [one] مستند واحد
        [two] مستندان
        [few] { $count } مستندات
        [many] { $count } مستندًا
       *[other] { $count } مستند
    }
kind-other =
    { $count ->
        [zero] { $count } ملف آخر
        [one] ملف آخر واحد
        [two] ملفان آخران
        [few] { $count } ملفات أخرى
        [many] { $count } ملفًا آخر
       *[other] { $count } ملف آخر
    }

new-folder-in = مجلد جديد في { $folder } · { $free } متاحة
into-folder = إلى { $folder } · { $free } متاحة
move-afterwards = نقل الأرشيف إلى سلة المهملات بعد ذلك
move-archive-to-bin = نقل الأرشيف إلى سلة المهملات
move-to-bin = نقل إلى سلة المهملات

warn-loose-title =
    { $count ->
        [zero] { $count } ملف متفرق
        [one] ملف متفرق واحد
        [two] ملفان متفرقان
        [few] { $count } ملفات متفرقة
        [many] { $count } ملفًا متفرقًا
       *[other] { $count } ملف متفرق
    }
warn-loose-about = تبقى معًا في مجلد جديد واحد
warn-grows-title = يتضاعف { $times } مرة
warn-grows-about = { $unpacked } من { $packed }، ويتوفر { $free }
warn-programs-title =
    { $count ->
        [zero] { $count } برنامج بالداخل
        [one] برنامج واحد بالداخل
        [two] برنامجان بالداخل
        [few] { $count } برامج بالداخل
        [many] { $count } برنامجًا بالداخل
       *[other] { $count } برنامج بالداخل
    }
warn-programs-about = { $names }. فك الضغط لا يشغّلها
program-chip = برنامج

locked-title = مقفل بكلمة مرور
locked-names-hidden = أسماء الملفات مخفية حتى يُفتح
locked-files-only = تُفتح ملفاته بكلمة المرور
password-placeholder = كلمة المرور
password-wrong = كلمة المرور هذه غير صحيحة.

unpacking-title = جارٍ فك ضغط { $name }
packing-title = جارٍ ضغط { $name }
testing-title = جارٍ فحص { $name }
editing-title = جارٍ تحديث { $name }
progress-of = { $done } من { $whole }
progress-of-left = { $done } من { $whole } · { $left }
left-seconds =
    { $count ->
        [zero] بقي نحو { $count } ثانية
        [one] بقيت نحو ثانية واحدة
        [two] بقيت نحو ثانيتين
        [few] بقيت نحو { $count } ثوانٍ
        [many] بقي نحو { $count } ثانية
       *[other] بقي نحو { $count } ثانية
    }
left-minutes =
    { $count ->
        [zero] بقي نحو { $count } دقيقة
        [one] بقيت نحو دقيقة واحدة
        [two] بقيت نحو دقيقتين
        [few] بقيت نحو { $count } دقائق
        [many] بقي نحو { $count } دقيقة
       *[other] بقي نحو { $count } دقيقة
    }
left-moment = بقيت لحظة

unpacked-title = تم فك الضغط
unpacked-undo = تم فك الضغط · تراجع
unpacked-summary =
    { $count ->
        [zero] { $name } في { $folder } · { $count } ملف
        [one] { $name } في { $folder } · ملف واحد
        [two] { $name } في { $folder } · ملفان
        [few] { $name } في { $folder } · { $count } ملفات
        [many] { $name } في { $folder } · { $count } ملفًا
       *[other] { $name } في { $folder } · { $count } ملف
    }
packed-title = تم الضغط
packed-summary = { $name } في { $folder } · { $size }
drag-where-you-want = اسحبه إلى حيث تريد

damaged-title = هذا الأرشيف تالف
damaged-about = نهايته مفقودة، كما يحدث عند توقف التنزيل في المنتصف. احصل عليه مجددًا.
unsafe-title = لن يُفك ضغط هذا الأرشيف
unsafe-about = أحد أسمائه يؤدي خارج المجلد. لم يُكتب أي شيء.
no-room-title = لا توجد مساحة كافية
no-room-about = لا توجد مساحة كافية. يلزم { $needed } ويتوفر { $free }.
rar-title = لا يمكن فتح أرشيفات RAR بعد.
rar-about = يلزم برنامج آخر لفك ضغط أرشيفات RAR.
not-archive-title = هذا الملف ليس أرشيفًا
not-archive-about = محتواه لا يطابق أي نوع أرشيف يقرأه VDE.
unknown-method-title = يستخدم هذا الأرشيف طريقة غير معروفة
unknown-method-about = لا يستطيع VDE قراءة طريقة ضغط هذه الملفات.

tested-title = لا يوجد تلف
tested-about =
    { $count ->
        [zero] قُرئ { $count } ملف حتى النهاية
        [one] قُرئ ملف واحد حتى النهاية
        [two] قُرئ ملفان حتى النهاية
        [few] قُرئت كل { $count } ملفات حتى النهاية
        [many] قُرئ كل { $count } ملفًا حتى النهاية
       *[other] قُرئ كل { $count } ملف حتى النهاية
    }

nothing-open-title = لا يوجد أرشيف مفتوح
nothing-open-about = أفلت أرشيفًا هنا للاستعراض، أو ملفات لضغطها.

new-archive = أرشيف جديد
new-sources-one =
    { $count ->
        [zero] { $first } · { $count } ملف · { $size }
        [one] { $first } · ملف واحد · { $size }
        [two] { $first } · ملفان · { $size }
        [few] { $first } · { $count } ملفات · { $size }
        [many] { $first } · { $count } ملفًا · { $size }
       *[other] { $first } · { $count } ملف · { $size }
    }
new-sources-many =
    { $count ->
        [zero] { $first } و{ $more-count } غيرها · { $count } ملف · { $size }
        [one] { $first } و{ $more-count } غيرها · ملف واحد · { $size }
        [two] { $first } و{ $more-count } غيرها · ملفان · { $size }
        [few] { $first } و{ $more-count } غيرها · { $count } ملفات · { $size }
        [many] { $first } و{ $more-count } غيرها · { $count } ملفًا · { $size }
       *[other] { $first } و{ $more-count } غيرها · { $count } ملف · { $size }
    }
kind-label = النوع
kind-zip-about = يُفتح على كل حاسوب.
kind-seven-about = أصغر من ZIP. لا يفتحه كل حاسوب.
kind-tar-gz-about = شائع على لينكس. يحفظ الأذونات والروابط.
kind-tar-xz-about = الأصغر بينها، لكنه أبطأ في الإنشاء.
squeeze-label = الضغط
squeeze-fast = سريع
squeeze-normal = عادي
squeeze-small = صغير
squeeze-media-hint = الصور والفيديوهات لا تصغر كثيرًا.
save-in = الحفظ في
password-label = كلمة المرور

search-placeholder = البحث في هذا الأرشيف
column-name = الاسم
column-size = الحجم
chosen-summary =
    { $count ->
        [zero] { $count } محدد · { $size }
        [one] واحد محدد · { $size }
        [two] اثنان محددان · { $size }
        [few] { $count } محددة · { $size }
        [many] { $count } محددًا · { $size }
       *[other] { $count } محدد · { $size }
    }
drag-hint = اسحب ملفًا للخارج لأخذه وحده
search-empty-title = لا توجد نتائج
search-empty-about = جرّب جزءًا آخر من الاسم.

menu-add-files = إضافة ملفات…
menu-new-folder = مجلد جديد…
menu-test = فحص للتلف
menu-new-archive = أرشيف جديد…
menu-show-in-folder = إظهار في المجلد
menu-open = فتح
menu-preview = معاينة
menu-unpack-here = فك الضغط هنا
menu-unpack-to = فك الضغط إلى…
menu-copy-path = نسخ المسار
menu-rename = إعادة تسمية…
menu-delete = حذف من الأرشيف

dialog-new-folder = مجلد جديد
dialog-rename = إعادة تسمية
dialog-create = إنشاء
dialog-keep-going = متابعة في الخلفية
dialog-stop-and-close = إيقاف وإغلاق
dialog-close-title = العمل ما زال جاريًا
dialog-close-about = إغلاق النافذة يترك العمل للشريط.

preview-loading = جارٍ تحميل المعاينة…
preview-unavailable = لا توجد معاينة لهذا الملف.
preview-open = فتح

settings-group = الأرشيف
settings-open-how = فتح الأرشيفات
settings-open-how-about = اختر إن كان الأرشيف يسأل عن فك الضغط أم يُفتح للاستعراض أولًا
settings-ask = السؤال عن فك الضغط
settings-inside = استعراض
settings-bin-about = نقل الأرشيف إلى سلة المهملات بعد انتهاء فك الضغط

choose-archive-title = فتح أرشيف
choose-folder-title = اختيار مجلد
choose-files-title = إضافة ملفات إلى الأرشيف
filter-archives = الأرشيفات

status-copied-path = تم نسخ المسار
status-binned = نُقل إلى سلة المهملات
status-undone = تمت استعادة الأرشيف
status-added = أُضيف إلى الأرشيف
status-removed = أُزيل من الأرشيف
status-renamed = أُعيدت التسمية داخل الأرشيف
status-folder-made = أُضيف المجلد
status-open-failed = تعذر فتح { $name }
status-name-taken = يوجد في الأرشيف بالفعل ما يحمل الاسم { $name }
status-program-not-opened = لا تُشغَّل البرامج من داخل الأرشيف: { $name }
status-edit-failed = تعذر تعديل الأرشيف
status-bin-failed = تعذر نقل الأرشيف إلى سلة المهملات
status-undo-failed = تعذر استعادة الأرشيف
left-out =
    { $count ->
        [zero] لم يُترك شيء
        [one] تُرك عنصر واحد، كرابط يشير إلى الخارج
        [two] تُرك عنصران، كرابط يشير إلى الخارج
        [few] تُركت { $count } عناصر، كروابط تشير إلى الخارج
        [many] تُرك { $count } عنصرًا، كروابط تشير إلى الخارج
       *[other] تُرك { $count } عنصر، كروابط تشير إلى الخارج
    }
