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

export interface ErrorBody {
  code: string;
  message: string;
}

export interface ErrorResponse {
  error: ErrorBody;
}

export interface LiveResponse {
  status: string;
}

export interface ReadinessChecks {
  cache: string;
  database: string;
}

export interface ReadyResponse {
  checks: ReadinessChecks;
  status: string;
}

export type HealthLiveData = LiveResponse;

export type HealthReadyData = ReadyResponse;

export type HealthReadyError = ReadyResponse;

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
