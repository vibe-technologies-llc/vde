tasks = المهام
tasks-about = يعرض ما ينشغل به حاسوبك وينهي ما تعطّل.

this-computer = هذا الحاسوب
programs = البرامج
in-the-background = في الخلفية
desktop = سطح المكتب
system = النظام
a-program = برنامج
services = الخدمات
all-processes = كل العمليات
sorted-by = الترتيب حسب
does-not-answer = لا يستجيب

processor = المعالج
memory = الذاكرة
graphics = الرسوميات
disk = القرص
percent = { $share } %
a-second = { $amount }/ث
cores-count =
    { $count ->
        [one] نواة واحدة
        [two] نواتان
        [few] { $count } أنوية
        [many] { $count } نواة
       *[other] { $count } نواة
    }
each-core = كل نواة
core-numbered = النواة { $number }
speed = السرعة
temperature = الحرارة
power-drawn = الطاقة
available = المتاحة
in-swap = في ذاكرة التبديل
reading = القراءة
writing = الكتابة
is-asleep = نائمة
memory-of-the-card = ذاكرتها
drawing = 3D
video = الفيديو
computing = الحوسبة
copying = النسخ
gigahertz = { $number } GHz
degrees = { $degrees } °C
watts = { $number } W
go-to = انتقل إلى { $program }
command = الأمر
copy-the-command = نسخ الأمر
of-the-whole = من { $whole }
of-the-whole-and-swapped = من { $whole }، { $swapped } في ذاكرة التبديل
used-of = { $used } من { $whole }
free = { $size } متاحة
received = المستلَم
sent = المُرسَل
used = المستخدَم
on-for = يعمل منذ { $time }
days-and-hours = { $days } ي { $hours } س
hours-and-minutes = { $hours } س { $minutes } د
only-minutes = { $minutes } د
one-minute = دقيقة
five-minutes = 5 دقائق
one-hour = ساعة
ago = قبل { $time }
now = الآن
smaller = تصغير
using-the-most-now = الأكثر استخدامًا الآن
memory-nearly-full = الذاكرة ممتلئة تقريبًا
uses-the-most = { $program } هو الأكثر استخدامًا. أغلقه لتوفير مساحة.
show = إظهار

windows = النوافذ
processes = العمليات
windows-count =
    { $count ->
        [one] نافذة واحدة
        [two] نافذتان
        [few] { $count } نوافذ
        [many] { $count } نافذة
       *[other] { $count } نافذة
    }
processes-count =
    { $count ->
        [one] عملية واحدة
        [two] عمليتان
        [few] { $count } عمليات
        [many] { $count } عملية
       *[other] { $count } عملية
    }
threads-count =
    { $count ->
        [one] خيط واحد
        [two] خيطان
        [few] { $count } خيوط
        [many] { $count } خيطًا
       *[other] { $count } خيط
    }
since = منذ { $time }
on-desktop = سطح المكتب { $number }
on-all-desktops = كل أسطح المكتب
hung-title = { $program } لا يستجيب
hung-body = يضيع العمل غير المحفوظ إن أنهيته.
wait = انتظار
end-it = إنهاء
end = إنهاء
end-title = إنهاء { $program }؟
end-body = سيتوقف فورًا، ويضيع العمل غير المحفوظ.
has-ended = انتهى { $program } · تحررت { $size }
not-allowed = { $program } تابع للنظام ولا يمكن تغييره
not-yet-ended = لم ينتهِ { $program } بعد. ينتظر قرصًا أو النظام.

process = العملية
number = PID
person = المستخدم
priority = الأولوية
real-time = زمن حقيقي
high = عالية
normal = عادية
low = منخفضة
lowest = الأدنى
you = أنت
paused = متوقف مؤقتًا
thread = الخيط
state = الحالة
thread-runs = يعمل
thread-waits = ينتظر
thread-waits-for-a-drive = ينتظر قرصًا
thread-paused = متوقف مؤقتًا
thread-ended = انتهى
pause = إيقاف مؤقت
go-on = متابعة
is-copied = تم النسخ
search-processes = البحث في العمليات
name-number-or-command = الاسم أو PID أو الأمر

services-about = ما يعمل لك دون نافذة
no-services = لا يعمل systemd لك هنا، لذلك لا توجد خدمات لعرضها.
stopped-count =
    { $count ->
        [one] واحدة متوقفة
        [two] اثنتان متوقفتان
        [few] { $count } متوقفة
        [many] { $count } متوقفة
       *[other] { $count } متوقفة
    }
has-stopped = توقفت { $service } بشكل غير متوقع
starts-with-the-session = تبدأ مع الجلسة
start-with-the-session = البدء مع الجلسة
start = تشغيل
restart = إعادة التشغيل
show-log = إظهار السجل
more = المزيد
your-services = خدماتك
system-services = النظام
system-services-about = ما يفعله الحاسوب للجميع. يتطلب تغييره كلمة المرور.
start-with-the-computer = البدء مع الحاسوب
starts-with-the-computer = تبدأ مع الحاسوب
log-is-empty-about-the-system = يظهر سجل النظام للمسؤولين. إن لم تكن منهم فلن يظهر شيء.
end-system-body = يخص النظام أو شخصًا آخر. قد يتوقف ما يعتمد عليه عن العمل. ستُطلب منك كلمة المرور.
password-did-not-allow = لم تسمح كلمة المرور بهذا
no-helper = تعذّر ذلك لأن مساعد VDE لم يستجب
too-many-at-once = لدى { $program } عمليات أكثر من أن تُنهى دفعة واحدة
is-needed = لا يمكن تغيير { $service } من هنا لأن الحاسوب يحتاجه
not-turned = تعذّر تغيير { $service }
search-the-log = البحث في السجل
copy-what-is-shown = نسخ المعروض
log-is-empty = لا شيء في السجل بعد
log-is-empty-about = ما تكتبه الخدمة يظهر هنا فور وصوله.
no-line-matches = لا يوجد سطر مطابق
log-not-read = تعذّرت قراءة السجل
log-needs-journalctl = تعذّرت قراءة السجل: لم يبدأ journalctl.
log-stopped = لم يعد السجل متابَعًا: توقّف journalctl.
nothing-found = لم يُعثر على شيء
