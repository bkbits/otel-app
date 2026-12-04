<script setup lang="ts">
import { shallowRef } from "vue";
import { useRouter } from "vue-router";
import { Button, Input, InputPassword, message } from "antdv-next";
import { Activity } from "@lucide/vue";
import { apiErrorMessage } from "@/api/http";
import { useAuthStore } from "@/stores/auth";

const router = useRouter();
const auth = useAuthStore();
const username = shallowRef("");
const password = shallowRef("");
const error = shallowRef("");
const submitting = shallowRef(false);

async function login() {
  if (submitting.value) return;
  submitting.value = true;
  error.value = "";
  try {
    await auth.login({ username: username.value.trim(), password: password.value });
    await router.push("/");
  } catch (cause) {
    error.value = apiErrorMessage(cause, "登录失败，请稍后重试");
    message.error(error.value);
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <main class="login-page">
    <section class="surface login-card" aria-labelledby="login-title">
      <div class="login-mark"><Activity :size="24" /></div>
      <h1 id="login-title">登录 OpenTelemetry</h1>
      <p>默认账号 <code>admin</code>，密码 <code>admin@123</code></p>
      <form class="login-form" @submit.prevent="login">
        <label for="login-user">用户名</label>
        <Input id="login-user" v-model:value="username" autocomplete="username" required />
        <label for="login-password">密码</label>
        <InputPassword
          id="login-password"
          v-model:value="password"
          autocomplete="current-password"
          required
        />
        <p v-if="error" class="error" role="alert">{{ error }}</p>
        <Button type="primary" html-type="submit" size="large" :loading="submitting">登 录</Button>
      </form>
    </section>
  </main>
</template>

<style scoped>
.login-page {
  display: grid;
  place-items: center;
  min-height: calc(100svh - var(--topbar-height));
  padding: 28px 16px;
  background: linear-gradient(180deg, #e6eef8, #f2f6fa 72%);
}
.login-card {
  width: min(100%, 420px);
  padding: 34px;
}
.login-mark {
  width: 46px;
  height: 46px;
  display: grid;
  place-items: center;
  border-radius: 11px;
  background: #e9f2fe;
  color: var(--primary);
}
h1 {
  margin: 18px 0 8px;
  font-size: 25px;
}
p {
  margin: 0;
  color: var(--muted);
}
.login-form {
  display: grid;
  gap: 10px;
  margin: 24px 0 20px;
}
.login-form label {
  font-weight: 600;
}
.login-form label:not(:first-child),
.login-form button {
  margin-top: 7px;
}
.error {
  color: #a73832;
}
</style>
