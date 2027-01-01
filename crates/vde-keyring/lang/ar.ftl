keyring = حلقة المفاتيح
keyring-about = تعرض ما تحفظه البرامج في حلقة مفاتيحك ومن يحق له قراءته.
opened = مفتوحة
lock-now = قفل الآن
lock-with-the-screen = القفل مع الشاشة
lock-after-resting = القفل بعد السكون
rest-never = أبدًا
rest-minutes =
    { $count ->
        [one] دقيقة واحدة
        [two] دقيقتان
        [few] { $count } دقائق
        [many] { $count } دقيقة
       *[other] { $count } دقيقة
    }
rest-hours =
    { $count ->
        [one] ساعة واحدة
        [two] ساعتان
        [few] { $count } ساعات
        [many] { $count } ساعة
       *[other] { $count } ساعة
    }
ask-before-programs-read = السؤال قبل أن تقرأ البرامج
save-a-copy = حفظ نسخة مقفلة…
bring-back-a-saved-copy = استعادة نسخة محفوظة…

search-the-keyring = البحث في حلقة المفاتيح
programs = البرامج
keyrings = حلقات المفاتيح
new-keyring = حلقة مفاتيح جديدة
lately = مؤخرًا
login = تسجيل الدخول
until-you-log-out = حتى تسجيل الخروج
unknown-program = برنامج غير معروف

keeps-things =
    { $count ->
        [one] يحفظ شيئًا واحدًا
        [two] يحفظ شيئين
        [few] يحفظ { $count } أشياء
        [many] يحفظ { $count } شيئًا
       *[other] يحفظ { $count } شيء
    }
keeps-nothing = لا يحفظ شيئًا خاصًا به
keeps-nothing-and-may-read =
    { $count ->
        [one] لا يحفظ شيئًا خاصًا به، وسُمح له بقراءة شيء واحد
        [two] لا يحفظ شيئًا خاصًا به، وسُمح له بقراءة شيئين
        [few] لا يحفظ شيئًا خاصًا به، وسُمح له بقراءة { $count } أشياء
        [many] لا يحفظ شيئًا خاصًا به، وسُمح له بقراءة { $count } شيئًا
       *[other] لا يحفظ شيئًا خاصًا به، وسُمح له بقراءة { $count } شيء
    }
what-it-keeps = ما يحفظه
allowed-for-good = مسموح له دائمًا
kept-by-and-allowed = يحفظه { $program } · سُمح { $when }
what-it-may-read = ما يحق له قراءته
when-it-wants-to-read = عندما يريد قراءة شيء
ask = السؤال
always = دائمًا
never = أبدًا
what-the-rules-mean = السؤال: لما أنشأه غيره. أبدًا: لكل شيء.
who-came-for-its-things = من طلب أشياءه
nobody-came = لم يطلبها أحد بعد
nothing-was-asked = لم يُطلب شيء بعد
nothing-was-asked-about = يُدرج هنا كل برنامج يقرأ سرًّا
read-one = قرأ { $program } واحدًا
asked-for-one = طلب { $program } واحدًا

entry-line = في «{ $ring }» · تغير { $changed } · قُرئ { $read }
entry-line-unread = في «{ $ring }» · تغير { $changed } · لم يُقرأ قط
read-today = قُرئ اليوم في { $time }
read-yesterday = قُرئ أمس في { $time }
read-at = قُرئ { $when }
not-read-yet = لم يُقرأ بعد
today-at = اليوم في { $time }
yesterday-at = أمس في { $time }
day-at = { $day } في { $time }
today-comma = اليوم، { $time }
yesterday-comma = أمس، { $time }
day-comma = { $day }، { $time }

secret = السر
show-secret = إظهار السر
shown-but-not-told = ظاهر على الشاشة ولا يُبلَّغ للبرامج الأخرى
hide-secret = إخفاء السر
change = تغيير
copy-secret = نسخ السر
not-text = هذا ليس نصًا، فلا يمكن إظهاره أو نسخه.
new-secret = سر جديد
will-use-this = سيستخدم { $program } هذا من الآن.
change-secret = تغيير السر…
rename-ellipsis = إعادة التسمية…
rename-entry = إعادة التسمية
keep-the-name = اعتماد الاسم
leave-the-name = ترك الاسم كما كان
more = المزيد
fold = إغلاق
unfold = فتح
also-read-by = يقرؤه أيضًا
allowed-since = منذ { $when }
take-back = سحب الإذن
made-by = أنشأه { $program } في { $when }
remove = إزالة
move-to = نقل إلى
move-to-another-keyring = نقل إلى حلقة مفاتيح أخرى
chosen-count =
    { $count ->
        [one] المحدد: 1
        [two] المحدد: 2
        [few] المحدد: { $count }
        [many] المحدد: { $count }
       *[other] المحدد: { $count }
    }

secret-copied = نُسخ السر
leaves-the-clipboard = يغادر الحافظة خلال { $seconds } ث
clear-now = مسح الآن
removed-one = أُزيل «{ $name }»
removed-many =
    { $count ->
        [one] أُزيل شيء واحد
        [two] أُزيل شيئان
        [few] أُزيلت { $count } أشياء
        [many] أُزيل { $count } شيئًا
       *[other] أُزيل { $count } شيء
    }

which-read-what = أي برنامج قرأ ماذا، وما رُفض
all = الكل
refused = المرفوض
read-by = قرأه { $program }
program-asked = طلبه { $program }
you-said-no = قلت لا
set-to-never = مضبوط على «أبدًا»
nothing-refused = لم يُرفض شيء

the-usual-keyring =
    { $count ->
        [one] حلقة المفاتيح الافتراضية · شيء واحد
        [two] حلقة المفاتيح الافتراضية · شيئان
        [few] حلقة المفاتيح الافتراضية · { $count } أشياء
        [many] حلقة المفاتيح الافتراضية · { $count } شيئًا
       *[other] حلقة المفاتيح الافتراضية · { $count } شيء
    }
a-keyring =
    { $count ->
        [one] شيء واحد
        [two] شيئان
        [few] { $count } أشياء
        [many] { $count } شيئًا
       *[other] { $count } شيء
    }
for-every-keyring = لكل حلقات المفاتيح
opens-when-you-sign-in = تُفتح عند تسجيل الدخول
with-the-password-of-this-computer = بكلمة مرور هذا الحاسوب
when-nothing-was-touched = عندما لا يُلمس شيء لفترة
a-locked-copy = نسخة مقفلة
a-locked-copy-about = ملف واحد فيه كل حلقات المفاتيح، لا يُفتح إلا بكلمة مرور
save-ellipsis = حفظ…
bring-back-ellipsis = استعادة…
this-keyring = حلقة المفاتيح هذه
usual-keyring = حلقة المفاتيح الافتراضية
programs-keep-new-things-here = تحفظ البرامج الأشياء الجديدة هنا
gone-at-log-out = ما يُحفظ هنا يزول عند تسجيل الخروج، ولا يُكتب أبدًا.
remove-keyring = إزالة حلقة المفاتيح…
make-it-the-usual-one = جعلها الافتراضية

found-count =
    { $count ->
        [one] وُجد شيء واحد
        [two] وُجد شيئان
        [few] وُجدت { $count } أشياء
        [many] وُجد { $count } شيئًا
       *[other] وُجد { $count } شيء
    }
found-in-one = في «{ $ring }».
found-in-two = في «{ $first }» و«{ $second }».
found-in-several = في عدة حلقات مفاتيح.
nothing-called = لا شيء باسم «{ $query }»
searched-everywhere = جرى البحث في كل حلقات المفاتيح.
clear-search = مسح البحث

locked-title = حلقة المفاتيح مقفلة
locked-about = افتحها بكلمة المرور التي تسجل الدخول بها.
password = كلمة المرور
locks-both =
    { $count ->
        [one] تُقفل مع الشاشة، وبعد دقيقة واحدة من السكون.
        [two] تُقفل مع الشاشة، وبعد دقيقتين من السكون.
        [few] تُقفل مع الشاشة، وبعد { $count } دقائق من السكون.
        [many] تُقفل مع الشاشة، وبعد { $count } دقيقة من السكون.
       *[other] تُقفل مع الشاشة، وبعد { $count } دقيقة من السكون.
    }
locks-with-the-screen = تُقفل مع الشاشة.
locks-after-rest =
    { $count ->
        [one] تُقفل بعد دقيقة واحدة من السكون.
        [two] تُقفل بعد دقيقتين من السكون.
        [few] تُقفل بعد { $count } دقائق من السكون.
        [many] تُقفل بعد { $count } دقيقة من السكون.
       *[other] تُقفل بعد { $count } دقيقة من السكون.
    }
not-the-password = ليست هذه كلمة مرور هذا الحاسوب.
a-moment = لحظة…
cannot-check = لا يمكن التحقق من كلمة المرور على هذا الحاسوب.
former-title = تغيرت كلمة مرورك
former-about = اكتب السابقة مرة واحدة. بعدها تُفتح حلقة المفاتيح بالجديدة.
former-password = كلمة المرور السابقة
not-the-former-password = ليست هذه كلمة المرور السابقة.
start-a-new-keyring = بدء حلقة مفاتيح جديدة
old-one-is-put-aside = تُنحّى القديمة جانبًا ولا تُرمى.

nothing-kept-title = لا شيء محفوظ بعد
nothing-kept-about = عندما يحفظ برنامج كلمة مرور أو مفتاحًا، يظهر هنا.
bring-back-a-copy-button = استعادة نسخة محفوظة
open-and-locks-with-the-screen = حلقة المفاتيح مفتوحة. تُقفل مع الشاشة.
open-now = حلقة المفاتيح مفتوحة.

will-not-open = تعذر فتح حلقة المفاتيح. ملفها تالف.
bring-back-a-copy = استعادة نسخة
nothing-to-show = لا شيء للعرض
file-left-as-it-was = تُرك الملف كما هو، كي لا يضيع المزيد.

unreachable-title = تعذر الوصول إلى حلقة المفاتيح
unreachable-about = الخدمة التي تحفظها لا ترد.
try-again = إعادة المحاولة
reaching = جارٍ البحث عن حلقة المفاتيح…

new-keyring-about = تُفتح بكلمة المرور التي تسجل الدخول بها.
make-keyring = إنشاء
keyring-name = اسم حلقة المفاتيح
remove-keyring-title = إزالة حلقة المفاتيح
remove-the-keyring = إزالة حلقة المفاتيح «{ $name }»؟
remove-the-keyring-about =
    { $count ->
        [one] الشيء الذي فيها يزول نهائيًا. ستطلب منك البرامج التي تحتاجه أن تسجل الدخول من جديد.
        [two] الشيئان اللذان فيها يزولان نهائيًا. ستطلب منك البرامج التي تحتاجهما أن تسجل الدخول من جديد.
        [few] الأشياء الـ{ $count } التي فيها تزول نهائيًا. ستطلب منك البرامج التي تحتاجها أن تسجل الدخول من جديد.
        [many] الأشياء الـ{ $count } التي فيها تزول نهائيًا. ستطلب منك البرامج التي تحتاجها أن تسجل الدخول من جديد.
       *[other] الأشياء الـ{ $count } التي فيها تزول نهائيًا. ستطلب منك البرامج التي تحتاجها أن تسجل الدخول من جديد.
    }
remove-the-empty-keyring-about = لا شيء فيها.
remove-for-good = إزالة نهائية
keep-it = الإبقاء عليها
save-a-copy-title = حفظ نسخة مقفلة
save-a-copy-about = لا تُفتح النسخة إلا بكلمة المرور التي تضعها لها هنا.
copy-password = كلمة مرور النسخة
once-more = مرة أخرى
the-passwords-differ = كلمتا المرور مختلفتان.
bring-back-title = استعادة نسخة محفوظة
bring-back-about = اكتب كلمة مرور { $file }.
bring-back = استعادة
not-the-copy-password = ليست هذه كلمة مرور هذه النسخة.
not-a-copy = هذا الملف ليس نسخة من حلقة مفاتيح.
copy-file-name = نسخة حلقة المفاتيح.vde-keyring
choose-where-to-save = حفظ النسخة المقفلة
choose-the-copy = اختيار نسخة محفوظة

copy-saved = حُفظت النسخة
copy-not-saved = لم تُحفظ النسخة: { $why }
brought-back =
    { $count ->
        [one] استُعيد شيء واحد
        [two] استُعيد شيئان
        [few] استُعيدت { $count } أشياء
        [many] استُعيد { $count } شيئًا
       *[other] استُعيد { $count } شيء
    }
not-brought-back = لم تُستعد النسخة: { $why }
not-done = لم يتم ذلك: { $why }
the-keyring-is-locked = حلقة المفاتيح مقفلة.
it-is-gone = لم يعد موجودًا.
not-understood = لم يُفهم رد حلقة المفاتيح.
no-file-chooser = لا يمكن اختيار ملف: { $why }

bring-over-from = جلب كلمات المرور من { $desktop }
bring-over-from-ellipsis = جلب كلمات المرور من { $desktop }…
bring-over-from-about = اكتب كلمة المرور التي يحميها بها { $desktop }. غالبًا هي التي تسجّل الدخول بها. يبقى ما يحفظه { $desktop } كما هو.
bring-over-without-a-password = يحفظ { $desktop } هذه بلا كلمة مرور، فلا حاجة إليها. يبقى ما يحفظه { $desktop } كما هو.
keeps-passwords-too = يحفظ { $desktop } كلمات مرور هنا أيضًا
stays-as-it-is = اجلبها إلى حلقة المفاتيح هذه. تبقى كلمات مرور { $desktop } كما هي.
bring-over-ellipsis = جلب…
bring-over = جلب
wallet = أيّها
not-the-wallet-password = كلمة المرور هذه لا تفتحها.
sealed-with-gnupg = هذه المحفظة مقفلة بمفتاح GnuPG ولا يمكن فتحها هنا.
wallet-not-read = تتعذر قراءتها: { $why }
found-in-the-wallet =
    { $count ->
        [0] لا شيء فيها.
        [one] فيها شيء واحد.
        [two] فيها شيئان.
        [few] فيها { $count } أشياء.
        [many] فيها { $count } شيئًا.
       *[other] فيها { $count } شيء.
    }
there-already =
    { $count ->
        [one] واحد منها موجود في حلقة مفاتيحك ويبقى كما هو.
        [two] اثنان منها موجودان في حلقة مفاتيحك ويبقيان كما هما.
       *[other] { $count } منها موجودة في حلقة مفاتيحك وتبقى كما هي.
    }
would-come-over =
    { $count ->
        [one] سيُجلب واحد.
        [two] سيُجلب اثنان.
       *[other] سيُجلب { $count }.
    }
asked-when-a-program-reads-them = ستُسأل في أول مرة يريد فيها برنامج قراءة أحدها.
comes-over = جارٍ الجلب…
came-over =
    { $count ->
        [one] جُلب شيء واحد
        [two] جُلب شيئان
        [few] جُلبت { $count } أشياء
        [many] جُلب { $count } شيئًا
       *[other] جُلب { $count } شيء
    }
not-come-over = لم يُجلب شيء: { $why }
