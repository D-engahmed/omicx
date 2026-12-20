export const PRODUCT_NAME = 'OMICX';

export const SUPPORTED_LOCALES = ['en', 'ar'] as const;

export type SupportedLocale = (typeof SUPPORTED_LOCALES)[number];

export const DEFAULT_LOCALE: SupportedLocale = 'en';

export const FOUNDATION_STAGE = 'Step 01 · Foundation';
