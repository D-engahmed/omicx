/* eslint-disable */
/* tslint:disable */
// @ts-nocheck
/*
 * ---------------------------------------------------------------
 * ## THIS FILE WAS GENERATED VIA SWAGGER-TYPESCRIPT-API        ##
 * ##                                                           ##
 * ## AUTHOR: acacode                                           ##
 * ## SOURCE: https://github.com/acacode/swagger-typescript-api ##
 * ---------------------------------------------------------------
 */

export enum MembershipState {
  Active = "active",
  Suspended = "suspended",
  Removed = "removed",
}

export enum MembershipRole {
  Owner = "owner",
  Administrator = "administrator",
  Supervisor = "supervisor",
  SupportAgent = "support_agent",
}

export interface AcceptedResponse {
  message: string;
  status: string;
}

export interface AccountSummary {
  email: string;
  email_verified: boolean;
  /** @format uuid */
  id: string;
}

export interface CreateOrganizationRequest {
  name: string;
}

export interface ErrorBody {
  code: string;
  message: string;
}

export interface ErrorResponse {
  error: ErrorBody;
}

export interface ForgotPasswordRequest {
  email: string;
}

export interface LiveResponse {
  status: string;
}

export interface LoginRequest {
  email: string;
  password: string;
}

export interface MeResponse {
  account: AccountSummary;
  membership?: MembershipSummary | null;
}

export interface MembershipSummary {
  /** @format uuid */
  id: string;
  organization: OrganizationSummary;
  role: MembershipRole;
  state: MembershipState;
}

export interface OrganizationBootstrapResponse {
  membership: MembershipSummary;
  organization: OrganizationSummary;
}

export interface OrganizationSummary {
  /** @format uuid */
  id: string;
  name: string;
}

export interface ReadinessChecks {
  cache: string;
  database: string;
}

export interface ReadyResponse {
  checks: ReadinessChecks;
  status: string;
}

export interface RegisterRequest {
  email: string;
  password: string;
}

export interface ResendVerificationRequest {
  email: string;
}

export interface ResetPasswordRequest {
  new_password: string;
  token: string;
}

export interface StatusResponse {
  status: string;
}

export interface VerifyEmailRequest {
  token: string;
}

export type LoginData = StatusResponse;

export type LoginError = ErrorResponse;

export type LogoutData = StatusResponse;

export type LogoutError = ErrorResponse;

export type ForgotPasswordData = AcceptedResponse;

export type ForgotPasswordError = ErrorResponse;

export type ResetPasswordData = StatusResponse;

export type ResetPasswordError = ErrorResponse;

export type RegisterData = AcceptedResponse;

export type RegisterError = ErrorResponse;

export type ResendVerificationData = AcceptedResponse;

export type ResendVerificationError = ErrorResponse;

export type VerifyEmailData = StatusResponse;

export type VerifyEmailError = ErrorResponse;

export type MeData = MeResponse;

export type MeError = ErrorResponse;

export type CreateOrganizationData = OrganizationBootstrapResponse;

export type CreateOrganizationError = ErrorResponse;

export type HealthLiveData = LiveResponse;

export type HealthReadyData = ReadyResponse;

export type HealthReadyError = ReadyResponse;

export namespace Api {
  /**
   * No description
   * @tags auth
   * @name Login
   * @request POST:/api/v1/auth/login
   */
  export namespace Login {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = LoginRequest;
    export type RequestHeaders = {};
    export type ResponseBody = LoginData;
  }

  /**
   * No description
   * @tags auth
   * @name Logout
   * @request POST:/api/v1/auth/logout
   */
  export namespace Logout {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = LogoutData;
  }

  /**
   * No description
   * @tags auth
   * @name ForgotPassword
   * @request POST:/api/v1/auth/password/forgot
   */
  export namespace ForgotPassword {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = ForgotPasswordRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ForgotPasswordData;
  }

  /**
   * No description
   * @tags auth
   * @name ResetPassword
   * @request POST:/api/v1/auth/password/reset
   */
  export namespace ResetPassword {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = ResetPasswordRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ResetPasswordData;
  }

  /**
   * No description
   * @tags auth
   * @name Register
   * @request POST:/api/v1/auth/register
   */
  export namespace Register {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = RegisterRequest;
    export type RequestHeaders = {};
    export type ResponseBody = RegisterData;
  }

  /**
   * No description
   * @tags auth
   * @name ResendVerification
   * @request POST:/api/v1/auth/resend-verification
   */
  export namespace ResendVerification {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = ResendVerificationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = ResendVerificationData;
  }

  /**
   * No description
   * @tags auth
   * @name VerifyEmail
   * @request POST:/api/v1/auth/verify-email
   */
  export namespace VerifyEmail {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = VerifyEmailRequest;
    export type RequestHeaders = {};
    export type ResponseBody = VerifyEmailData;
  }

  /**
   * No description
   * @tags auth
   * @name Me
   * @request GET:/api/v1/me
   * @secure
   */
  export namespace Me {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = MeData;
  }

  /**
   * No description
   * @tags organizations
   * @name CreateOrganization
   * @summary Creates the authenticated user's initial BPO Organization and Owner Membership atomically. Owner identity and role are never read from the body.
   * @request POST:/api/v1/organizations
   * @secure
   */
  export namespace CreateOrganization {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = CreateOrganizationRequest;
    export type RequestHeaders = {};
    export type ResponseBody = CreateOrganizationData;
  }
}

export namespace Health {
  /**
   * No description
   * @tags health
   * @name HealthLive
   * @request GET:/health/live
   */
  export namespace HealthLive {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = HealthLiveData;
  }

  /**
   * No description
   * @tags health
   * @name HealthReady
   * @request GET:/health/ready
   */
  export namespace HealthReady {
    export type RequestParams = {};
    export type RequestQuery = {};
    export type RequestBody = never;
    export type RequestHeaders = {};
    export type ResponseBody = HealthReadyData;
  }
}
