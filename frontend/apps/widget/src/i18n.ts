import { DEFAULT_LOCALE, SUPPORTED_LOCALES, type SupportedLocale } from '@omicx/shared';
import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';

export const translationResources = {
  en: {
    translation: {
      documentTitle: 'Website Chat',
      brand: 'Website Chat',
      languageLabel: 'Language',
      languageEnglish: 'English',
      languageArabic: 'العربية',
      loading: 'Loading chat…',
      loadingStatus: 'Preparing your conversation securely.',
      unavailableTitle: 'Chat is unavailable',
      unavailableBody: 'This chat is not available right now. Please try again later.',
      originRejectedTitle: 'This website cannot open chat',
      originRejectedBody: 'The website address is not authorized for this chat connection.',
      missingConnectionTitle: 'Chat is not configured',
      missingConnectionBody: 'No Website Chat connection was provided.',
      bridgeErrorTitle: 'Chat could not be opened',
      bridgeErrorBody: 'Open this chat from the website where it is installed.',
      loadErrorTitle: 'Chat could not be loaded',
      loadErrorBody: 'Check your connection and try again.',
      retry: 'Try again',
      testMode: 'Activation test mode: this conversation is flagged as a test.',
      welcomeFallback: 'Hello! How can we help you today?',
      conversationLabel: 'Conversation messages',
      emptyConversation: 'Send a message to start the conversation.',
      you: 'You',
      agent: 'Support',
      messageLabel: 'Message',
      messagePlaceholder: 'Write your message…',
      send: 'Send',
      sending: 'Sending…',
      resolvedNotice:
        'This conversation was resolved. Sending a new message starts a new conversation.',
      expiredTitle: 'Your chat session expired',
      expiredBody: 'Start a new chat to continue. A new visitor session will be created.',
      startNewChat: 'Start a new chat',
      sendError: 'Your message could not be sent. Please try again.',
      unavailableSendError: 'Chat is currently unavailable. Your message was not sent.',
      characterCount: '{{count}} / 4000',
      footerNote: 'Powered by OMICX',
    },
  },
  ar: {
    translation: {
      documentTitle: 'الدردشة عبر الموقع',
      brand: 'الدردشة عبر الموقع',
      languageLabel: 'اللغة',
      languageEnglish: 'English',
      languageArabic: 'العربية',
      loading: 'جارٍ تحميل الدردشة…',
      loadingStatus: 'جارٍ تجهيز محادثتك بشكل آمن.',
      unavailableTitle: 'الدردشة غير متاحة',
      unavailableBody: 'هذه الدردشة غير متاحة الآن. يرجى المحاولة لاحقًا.',
      originRejectedTitle: 'هذا الموقع لا يمكنه فتح الدردشة',
      originRejectedBody: 'عنوان الموقع غير مصرح له باستخدام اتصال الدردشة هذا.',
      missingConnectionTitle: 'الدردشة غير مهيأة',
      missingConnectionBody: 'لم يتم توفير اتصال دردشة عبر الموقع.',
      bridgeErrorTitle: 'تعذر فتح الدردشة',
      bridgeErrorBody: 'افتح هذه الدردشة من الموقع المثبت عليها.',
      loadErrorTitle: 'تعذر تحميل الدردشة',
      loadErrorBody: 'تحقق من اتصالك وحاول مرة أخرى.',
      retry: 'إعادة المحاولة',
      testMode: 'وضع اختبار التفعيل: هذه المحادثة مسجلة كاختبار.',
      welcomeFallback: 'مرحبًا! كيف يمكننا مساعدتك اليوم؟',
      conversationLabel: 'رسائل المحادثة',
      emptyConversation: 'أرسل رسالة لبدء المحادثة.',
      you: 'أنت',
      agent: 'الدعم',
      messageLabel: 'الرسالة',
      messagePlaceholder: 'اكتب رسالتك…',
      send: 'إرسال',
      sending: 'جارٍ الإرسال…',
      resolvedNotice: 'تمت تسوية هذه المحادثة. إرسال رسالة جديدة يبدأ محادثة جديدة.',
      expiredTitle: 'انتهت صلاحية جلسة الدردشة',
      expiredBody: 'ابدأ دردشة جديدة للمتابعة. سيتم إنشاء جلسة زائر جديدة.',
      startNewChat: 'بدء دردشة جديدة',
      sendError: 'تعذر إرسال رسالتك. يرجى المحاولة مرة أخرى.',
      unavailableSendError: 'الدردشة غير متاحة حاليًا. لم يتم إرسال رسالتك.',
      characterCount: '{{count}} / 4000',
      footerNote: 'مدعوم بواسطة OMICX',
    },
  },
} as const;

void i18n.use(initReactI18next).init({
  resources: translationResources,
  lng: DEFAULT_LOCALE,
  fallbackLng: DEFAULT_LOCALE,
  supportedLngs: [...SUPPORTED_LOCALES],
  initAsync: false,
  interpolation: { escapeValue: false },
});

export function normalizeLocale(value: string | undefined): SupportedLocale {
  return value?.toLowerCase().startsWith('ar') ? 'ar' : 'en';
}

export default i18n;
