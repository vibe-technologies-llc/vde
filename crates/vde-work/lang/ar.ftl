could-not-read = تعذرت قراءة { $path }
could-not-write = تعذرت الكتابة في { $path }
neither-file-nor-folder = { $path } ليس ملفًا ولا مجلدًا
into-itself = لا يمكن وضع { $path } داخل نفسه
not-a-name = { $name } ليس اسمًا صالحًا لملف
name-too-long = الاسم { $name } أطول من أن يكون اسم ملف
not-binned = تعذر نقل { $path } إلى سلة المهملات
not-replaced = تعذر نقل { $path } إلى سلة المهملات، فلم يُستبدل
not-known-where = لا شيء يدل على المكان الذي كان فيه { $path }
was-stopped = أُوقف العمل
not-joined = تعذر فتح { $share } على { $host }
not-parted = تعذر فصل { $path }
not-a-share = { $path } ليس مجلدًا مشتركًا مفتوحًا هنا
nobody-asks = لا أحد يطلب هذا
not-known-person = لا أحد في /etc/passwd يحمل الرقم { $person }
unsafe-bin = لا يمكن استعمال سلة المهملات في { $path } بأمان
link-of-another = { $path } رابط يملكه شخص آخر، لذلك لم يوضع هناك شيء
not-allowed = لم يُسمح بذلك
helper-not-started = تعذر تشغيل البرنامج المساعد
helper-not-understood = قال البرنامج المساعد ما لا يُفهم
changed-by-another = غيّر شخص آخر { $path }
only-to-be-read = { $path } للقراءة فقط
no-file = { $path } ليس ملفًا
not-written = تعذرت كتابة { $path }
half-written = كُتب { $path } جزئيًا فقط، وكامل محتواه في { $kept }
drive-is-full = القرص ممتلئ، لذلك لم يُكتب كل شيء
room-is-used-up = نفدت حصتك من مساحة هذا القرص، لذلك لم يُكتب كل شيء
drive-only-read = هذا القرص للقراءة فقط
has-no-right = لا تملك الإذن بذلك
is-not-there = غير موجود
may-nothing = لا وصول
may-read = يمكنه العرض
may-change = يمكنه العرض والتغيير
copying = نسخ { $name }
moving = نقل { $name }
linking = إنشاء رابط: { $name }
binning = النقل إلى سلة المهملات: { $name }
putting-back = إرجاع { $name }
deleting = حذف { $name }
renaming = إعادة تسمية { $name }
making = إنشاء { $name }
changing-allowed = تغيير الأذونات: { $name }
undoing = تراجع: { $name }
doing-again = إعادة: { $name }
unpacking = فك ضغط { $name }
packing = ضغط { $name }
needs-a-password = { $path } محمي بكلمة مرور
wrong-password = كلمة المرور لـ { $path } خاطئة
no-archive = { $path } ليس أرشيفًا يمكن قراءته
rar-not-read = { $path } أرشيف RAR ولا يمكن قراءته
archive-damaged = { $path } تالف، لذلك لم يُفك ضغطه
archive-unknown-method = { $path } مضغوط بطريقة لا يمكن قراءتها
archive-needs-memory = فك ضغط { $path } يحتاج إلى ذاكرة أكثر مما يمكن توفيره
archive-has-holes = { $path } يحوي ملفًا فيه فجوات ولا يمكن فك ضغطه
archive-reaches-outside = { $path } يذكر ملفات خارجه، لذلك لم يُفك ضغطه
archive-names-twice = { $path } يستعمل اسمًا واحدًا لملف ومجلد، لذلك لم يُفك ضغطه
archive-holds-too-much = { $path } يحوي ملفات أكثر من اللازم، لذلك لم يُفك ضغطه
archive-reading-ended = توقفت قراءة { $path } قبل أن تكتمل
archive-reading-silent = تعثرت قراءة { $path } فتُركت
no-room-to-unpack = لا توجد مساحة كافية لفك ضغط { $path }
changed-while-packed = تغيّر { $path } أثناء ضغطه
name-not-text = لا يمكن كتابة اسم { $path } في هذا النوع من الأرشيف
not-packed = تعذّر ضغط { $path }
left-out =
    { $count ->
        [zero] لم يُترك شيء من { $name }
        [one] تُرك شيء واحد من { $name }: جهاز أو رابط يقود إلى مكان آخر
        [two] تُرك شيئان من { $name }: أجهزة أو روابط تقود إلى مكان آخر
        [few] تُركت { $count } أشياء من { $name }: أجهزة أو روابط تقود إلى مكان آخر
        [many] تُرك { $count } شيئًا من { $name }: أجهزة أو روابط تقود إلى مكان آخر
       *[other] تُرك { $count } شيء من { $name }: أجهزة أو روابط تقود إلى مكان آخر
    }
title-bin = سلة المهملات
title-this-computer = هذا الحاسوب
title-home = المجلد الشخصي
