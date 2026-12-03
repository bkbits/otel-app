import axios from "axios";
import type { ApiErrorBody } from "./types";

/** 认证入口，401 时不触发跳转，避免登录页反复重定向 */
const AUTH_FREE_PATHS = ["/login", "/session"];

function isAuthFree(url: string | undefined) {
  if (!url) return false;
  const path = url.split("?")[0] ?? "";
  return AUTH_FREE_PATHS.some((item) => path.endsWith(item));
}

export const http = axios.create({
  baseURL: "/api",
  withCredentials: true,
  timeout: 30_000,
});

http.interceptors.response.use(
  (response) => response,
  (error: unknown) => {
    if (axios.isAxiosError(error) && error.response?.status === 401) {
      // 登录态失效：跳回登录页（已在登录页则不再跳转）
      if (!isAuthFree(error.config?.url) && window.location.pathname !== "/login") {
        window.location.assign("/login");
      }
    }
    return Promise.reject(error);
  },
);

/** 从接口错误中取出后端 message，取不到时用 fallback */
export function apiErrorMessage(error: unknown, fallback: string): string {
  if (axios.isAxiosError(error)) {
    const body = error.response?.data as ApiErrorBody | undefined;
    if (body?.message) return body.message;
    if (error.message) return error.message;
  }
  return fallback;
}
