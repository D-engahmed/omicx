import { DEFAULT_LOCALE, SUPPORTED_LOCALES, type SupportedLocale } from '@omicx/shared';
import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';

export const translationResources = {
  en: {
    translation: {
      documentTitle: 'Website Chat',
      brand: 'Website Chat',
      stageLabel: 'Step 01',
      heading: 'Chat with our team — foundation preview',
      description:
        'This is the Website Chat widget shell for Step 01. It is not connected to a Client Business yet.',
      languageLabel: 'Language',
      languageEnglish: 'English',
      languageArabic: 'العربية',
      statusLabel: 'Foundation shell',
      statusBody:
        'Messaging, visitor identity, and conversation history arrive in later milestones.',
      footerNote: 'No tenant data loaded',
    },
  },
  ar: {
    translation: {
      documentTitle: 'دردشة الموقع',
      brand: 'دردشة الموقع',
      stageLabel: 'المرحلة 01',
      heading: 'تحدث مع فريقنا — معاينة الأساس',
      description: 'هذا هو هيكل أداة دردشة الموقع للمرحلة الأولى. لم يتم ربطه بنشاط عميل بعد.',
      languageLabel: 'اللغة',
      languageEnglish: 'English',
      languageArabic: 'العربية',
      statusLabel: 'هيكل الأساس',
      statusBody: 'تصل المراسلة وهوية الزائر وسجل المحادثات في المراحل اللاحقة.',
      footerNote: 'لا توجد بيانات مستأجر محمّلة',
    },
  },
} as const;

void i18n.use(initReactI18next).init({
  resources: translationResources,
  lng: DEFAULT_LOCALE,
  fallbackLng: DEFAULT_LOCALE,
  supportedLngs: [...SUPPORTED_LOCALES],
  initAsync: false,
  interpolation: {
    escapeValue: false,
  },
});

export function normalizeLocale(value: string | undefined): SupportedLocale {
  return value?.toLowerCase().startsWith('ar') ? 'ar' : 'en';
}

export default i18n;
