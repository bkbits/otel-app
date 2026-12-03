import { ref } from "vue";
import { defineStore } from "pinia";
import { login as loginRequest, logout as logoutRequest, session } from "@/api";
import type { Credentials } from "@/api/types";

/** 登录态：用户名、会话检查与登录/登出动作。 */
export const useAuthStore = defineStore("auth", () => {
  /** 当前用户名，null 表示未登录 */
  const username = ref<string | null>(null);
  /** 是否已完成一次会话检查（避免每次导航都请求 /session） */
  const checked = ref(false);
  /** 进行中的检查，避免并发导航重复请求 */
  let pending: Promise<boolean> | null = null;

  /** 确保会话状态已确认，返回是否已登录。 */
  async function ensureSession(): Promise<boolean> {
    if (checked.value) return username.value !== null;
    pending ??= (async () => {
      try {
        const { username: name } = await session();
        username.value = name;
      } catch {
        username.value = null;
      } finally {
        checked.value = true;
        pending = null;
      }
      return username.value !== null;
    })();
    return pending;
  }

  /** 登录并记录会话。 */
  async function login(payload: Credentials): Promise<string> {
    const { username: name } = await loginRequest(payload);
    username.value = name;
    checked.value = true;
    return name;
  }

  /** 登出并清空会话（接口失败也保持本地登出态）。 */
  async function logout(): Promise<void> {
    try {
      await logoutRequest();
    } finally {
      username.value = null;
      checked.value = true;
    }
  }

  return { username, checked, ensureSession, login, logout };
});
