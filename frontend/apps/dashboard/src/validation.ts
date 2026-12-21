import { ApiClientError } from './api';

const ORGANIZATION_NAME_MAX_LENGTH = 120;
const EMAIL_MAX_LENGTH = 254;
const LOCAL_PART_MAX_LENGTH = 64;
const DOMAIN_MAX_LENGTH = 253;
const DOMAIN_LABEL_PATTERN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;
const ALPHABETIC_TLD_PATTERN = /^[A-Za-z]+$/;
const LOCAL_PART_SYMBOLS = ".!#$%&'*+/=?^_`{|}~-";

function hasControlCharacters(value: string): boolean {
  for (const character of value) {
    const codePoint = character.codePointAt(0) ?? 0;
    if (codePoint <= 0x1f || (codePoint >= 0x7f && codePoint <= 0x9f)) {
      return true;
    }
  }
  return false;
}

function isAllowedLocalPartCharacter(character: string): boolean {
  const codePoint = character.codePointAt(0) ?? 0;
  return (
    (codePoint >= 48 && codePoint <= 57) ||
    (codePoint >= 65 && codePoint <= 90) ||
    (codePoint >= 97 && codePoint <= 122) ||
    LOCAL_PART_SYMBOLS.includes(character)
  );
}

export function describeError(error: unknown, fallback: string): string {
  if (error instanceof ApiClientError) {
    switch (error.status) {
      case 0:
        return error.message;
      case 400:
        return error.message;
      case 401:
        return 'Your session has expired. Please sign in again.';
      case 403:
        return 'This request was blocked for security reasons. Refresh the page and try again.';
      case 409:
        return 'This action conflicts with your current account state. Refresh the page and try again.';
      case 429:
        return 'Too many attempts. Please wait a moment and try again.';
      case 503:
        return 'The service is temporarily unavailable. Please try again shortly.';
      default:
        return error.message;
    }
  }

  return fallback;
}

export function validateEmail(value: string): string | null {
  const trimmed = value.trim();
  if (trimmed.length === 0) {
    return 'Enter your email address.';
  }
  if (
    trimmed.length > EMAIL_MAX_LENGTH ||
    Array.from(trimmed).some((character) => (character.codePointAt(0) ?? 0) > 0x7f)
  ) {
    return 'Enter a valid email address.';
  }

  const parts = trimmed.split('@');
  if (parts.length !== 2) {
    return 'Enter a valid email address.';
  }
  const [localPart, domain] = parts;
  if (
    localPart.length === 0 ||
    localPart.length > LOCAL_PART_MAX_LENGTH ||
    domain.length === 0 ||
    domain.length > DOMAIN_MAX_LENGTH ||
    localPart.startsWith('.') ||
    localPart.endsWith('.') ||
    localPart.includes('..') ||
    !Array.from(localPart).every(isAllowedLocalPartCharacter)
  ) {
    return 'Enter a valid email address.';
  }

  const labels = domain.split('.');
  if (labels.length < 2) {
    return 'Enter a valid email address.';
  }
  if (!labels.every((label) => DOMAIN_LABEL_PATTERN.test(label))) {
    return 'Enter a valid email address.';
  }
  const tld = labels[labels.length - 1] ?? '';
  if (tld.length < 2 || !ALPHABETIC_TLD_PATTERN.test(tld)) {
    return 'Enter a valid email address.';
  }
  return null;
}

export function validatePassword(value: string): string | null {
  const length = Array.from(value).length;
  if (length < 12) {
    return 'Use at least 12 characters.';
  }
  if (length > 128) {
    return 'Use no more than 128 characters.';
  }
  if (!/\p{L}/u.test(value) || !/\p{N}/u.test(value)) {
    return 'Include at least one letter and one number.';
  }
  if (hasControlCharacters(value)) {
    return 'Remove control characters from the password.';
  }
  return null;
}

export function validateOrganizationName(value: string): string | null {
  const trimmed = value.trim();
  const length = Array.from(trimmed).length;
  if (length < 2) {
    return 'Use at least 2 characters for the organization name.';
  }
  if (length > ORGANIZATION_NAME_MAX_LENGTH) {
    return 'Use no more than 120 characters for the organization name.';
  }
  if (hasControlCharacters(trimmed)) {
    return 'Remove control characters from the organization name.';
  }
  return null;
}
