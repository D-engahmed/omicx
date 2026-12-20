import type { Health } from './generated/api';

export type {
  ErrorBody,
  ErrorResponse,
  Health,
  HealthLiveData,
  HealthReadyData,
  HealthReadyError,
  LiveResponse,
  ReadinessChecks,
  ReadyResponse,
} from './generated/api';

export type HealthLiveResponse = Health.HealthLive.ResponseBody;
export type HealthReadyResponse = Health.HealthReady.ResponseBody;

export const API_ROUTES = {
  healthLive: '/health/live',
  healthReady: '/health/ready',
  openapi: '/api/v1/openapi.json',
} as const;
