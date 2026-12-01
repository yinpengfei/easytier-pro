<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import {
    Button, Column, DataTable, Dialog, InputNumber, InputText, Select, Tag, ToggleSwitch, useToast,
} from 'primevue';
import ApiClient, { ProMachineOverview, ProRoutePolicy } from '../modules/api';

const props = defineProps<{
    api?: ApiClient;
}>();

const toast = useToast();
const policies = ref<ProRoutePolicy[]>([]);
const devices = ref<ProMachineOverview[]>([]);
const loading = ref(false);

const dialogVisible = ref(false);
const editingId = ref<string | null>(null);
const saving = ref(false);

const form = ref<Omit<ProRoutePolicy, 'id'>>({
    priority: 100,
    src: '',
    dst: '',
    mode: 'prefer_path',
    via: [],
    fallback: true,
    max_loss_pct: 15,
    enabled: true,
    protect_relay: true,
});
const viaText = ref('');

const modeOptions = [
    { label: '指定优先路径 (prefer_path)', value: 'prefer_path' },
    { label: '中继自动主备', value: 'relay_failover' },
    { label: '最优质量优先 / 放弃直连优先 (best_quality)', value: 'best_quality' },
    { label: '系统默认直连 (default)', value: 'default' },
];

const deviceIpOptions = computed(() => {
    return devices.value
        .filter((d) => d.virtual_ipv4)
        .map((d) => ({
            label: `${d.alias || d.hostname} (${d.virtual_ipv4})`,
            value: d.virtual_ipv4,
        }));
});

const ipLabel = (ip: string) => {
    const found = devices.value.find((d) => d.virtual_ipv4 === ip);
    return found ? `${found.alias || found.hostname} (${ip})` : ip;
};

const loadData = async () => {
    if (!props.api) return;
    loading.value = true;
    try {
        const [p, d] = await Promise.all([
            props.api.list_pro_policies(),
            props.api.get_pro_overview(),
        ]);
        policies.value = p;
        devices.value = d;
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '加载策略失败', detail: String(e), life: 3000 });
    } finally {
        loading.value = false;
    }
};

onMounted(loadData);

const openCreate = () => {
    editingId.value = null;
    form.value = {
        priority: 100,
        src: '',
        dst: '',
        mode: 'prefer_path',
        via: [],
        fallback: true,
        max_loss_pct: 15,
        enabled: true,
        protect_relay: true,
    };
    viaText.value = '';
    dialogVisible.value = true;
};

const openEdit = (row: ProRoutePolicy) => {
    editingId.value = row.id;
    form.value = {
        priority: row.priority,
        src: row.src,
        dst: row.dst,
        mode: row.mode,
        via: [...(row.via || [])],
        fallback: row.fallback,
        max_loss_pct: row.max_loss_pct,
        enabled: row.enabled,
        protect_relay: row.protect_relay,
    };
    viaText.value = (row.via || []).join(', ');
    dialogVisible.value = true;
};

const savePolicy = async () => {
    if (!props.api) return;
    if (!form.value.src.trim() || !form.value.dst.trim()) {
        toast.add({ severity: 'warn', summary: '请填写源节点和目的节点', life: 2500 });
        return;
    }
    saving.value = true;
    try {
        const payload = {
            ...form.value,
            src: form.value.src.trim(),
            dst: form.value.dst.trim(),
            via: viaText.value.split(/[,，\s]+/).map((s) => s.trim()).filter(Boolean),
        };
        if (editingId.value) {
            await props.api.update_pro_policy(editingId.value, payload);
            toast.add({ severity: 'success', summary: '策略已保存', life: 2500 });
        } else {
            await props.api.create_pro_policy(payload);
            toast.add({ severity: 'success', summary: '策略已保存', life: 2500 });
        }
        dialogVisible.value = false;
        await loadData();
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '保存策略失败', detail: String(e?.response?.data || e), life: 3500 });
    } finally {
        saving.value = false;
    }
};

const toggleEnabled = async (row: ProRoutePolicy) => {
    if (!props.api) return;
    try {
        await props.api.update_pro_policy(row.id, {
            enabled: !row.enabled,
        });
        toast.add({ severity: 'success', summary: '状态已保存', life: 2000 });
        await loadData();
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '更新失败', detail: String(e?.response?.data || e), life: 3000 });
    }
};

const removePolicy = async (row: ProRoutePolicy) => {
    if (!props.api) return;
    try {
        await props.api.delete_pro_policy(row.id);
        toast.add({ severity: 'success', summary: '已删除策略并同步', life: 2000 });
        await loadData();
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '删除失败', detail: String(e), life: 3000 });
    }
};

const appendVia = (ip: string) => {
    const list = viaText.value.split(/[,，\s]+/).map((s) => s.trim()).filter(Boolean);
    if (!list.includes(ip)) list.push(ip);
    viaText.value = list.join(', ');
};
</script>

<template>
    <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
            <div>
                <h2 class="text-2xl font-bold text-gray-800 dark:text-gray-100">链路策略 (Route Policies)</h2>
                <p class="text-sm text-gray-500">
                    支持指定优先中转路径（如 tx-gz → ali-hk2 → oracle-jp-03）、放弃直连优先走最优线路，并自动双向同步与生成中继白名单
                </p>
            </div>
            <div class="flex items-center gap-2">
                <Button icon="pi pi-refresh" severity="secondary" outlined @click="loadData" />
                <Button label="新建策略" icon="pi pi-plus" @click="openCreate" />
            </div>
        </div>

        <DataTable :value="policies" :loading="loading" stripedRows responsiveLayout="scroll" class="text-sm">
            <Column field="priority" header="优先级" sortable style="width: 5.5rem" />
            <Column header="源节点 (Src)" style="min-width: 11rem">
                <template #body="{ data }">{{ ipLabel(data.src) }}</template>
            </Column>
            <Column header="目的节点 (Dst)" style="min-width: 11rem">
                <template #body="{ data }">{{ ipLabel(data.dst) }}</template>
            </Column>
            <Column field="mode" header="调度模式" style="min-width: 9rem">
                <template #body="{ data }">
                    <Tag
                        :value="data.mode === 'relay_failover' ? '自动主备' : data.mode === 'prefer_path' ? '指定路径' : data.mode === 'best_quality' ? '最优线路' : '默认直连'"
                        :severity="data.mode === 'prefer_path' ? 'primary' : data.mode === 'best_quality' ? 'info' : 'secondary'"
                    />
                </template>
            </Column>
            <Column header="指定跳点 (Via)" style="min-width: 10rem">
                <template #body="{ data }">
                    <div class="flex flex-wrap gap-1">
                        <Tag v-for="(v, index) in data.via" :key="v"
                            :value="data.mode === 'relay_failover' ? (index === 0 ? '主 · ' : '备 · ') + ipLabel(v) : ipLabel(v)"
                            severity="contrast" />
                        <span v-if="!data.via || data.via.length === 0" class="text-gray-400">-</span>
                    </div>
                </template>
            </Column>
            <Column header="回退 / 阈值" style="min-width: 8rem">
                <template #body="{ data }">
                    <span>{{ data.mode === 'relay_failover' ? (data.fallback ? '两路失败后回退' : '严格主备') : data.fallback ? `回退 (≤${data.max_loss_pct}%)` : '不回退' }}</span>
                </template>
            </Column>
            <Column header="防蹭白名单" style="width: 6.5rem">
                <template #body="{ data }">
                    <Tag :value="data.protect_relay ? '已保护' : '关闭'" :severity="data.protect_relay ? 'success' : 'secondary'" />
                </template>
            </Column>
            <Column header="启用" style="width: 5rem">
                <template #body="{ data }">
                    <ToggleSwitch :modelValue="data.enabled" @update:modelValue="() => toggleEnabled(data)" />
                </template>
            </Column>
            <Column header="操作" style="width: 8rem">
                <template #body="{ data }">
                    <div class="flex items-center gap-1">
                        <Button icon="pi pi-pencil" text rounded size="small" @click="openEdit(data)" />
                        <Button icon="pi pi-trash" text rounded size="small" severity="danger" @click="removePolicy(data)" />
                    </div>
                </template>
            </Column>
        </DataTable>

        <Dialog v-model:visible="dialogVisible" :header="editingId ? '编辑链路策略' : '新建链路策略'" modal class="w-[34rem]">
            <div class="space-y-3">
                <div class="grid grid-cols-2 gap-3">
                    <div>
                        <label class="block text-sm font-medium mb-1">优先级 (越小越优先)</label>
                        <InputNumber v-model="form.priority" class="w-full" :min="1" :max="9999" />
                    </div>
                    <div v-if="form.mode !== 'relay_failover'">
                        <label class="block text-sm font-medium mb-1">最大容忍丢包率 (%)</label>
                        <InputNumber v-model="form.max_loss_pct" class="w-full" :min="0" :max="100" />
                    </div>
                </div>

                <div>
                    <label class="block text-sm font-medium mb-1">源节点 IP / CIDR / *</label>
                    <div class="flex gap-2">
                        <InputText v-model="form.src" class="flex-1 font-mono" placeholder="例如 172.30.1.100" />
                        <Select
                            :options="deviceIpOptions"
                            optionLabel="label"
                            optionValue="value"
                            placeholder="快速选择"
                            class="w-44"
                            @update:modelValue="(v) => form.src = v"
                        />
                    </div>
                </div>

                <div>
                    <label class="block text-sm font-medium mb-1">目的节点 IP / CIDR / *</label>
                    <div class="flex gap-2">
                        <InputText v-model="form.dst" class="flex-1 font-mono" placeholder="例如 172.30.12.3" />
                        <Select
                            :options="deviceIpOptions"
                            optionLabel="label"
                            optionValue="value"
                            placeholder="快速选择"
                            class="w-44"
                            @update:modelValue="(v) => form.dst = v"
                        />
                    </div>
                </div>

                <div>
                    <label class="block text-sm font-medium mb-1">调度模式</label>
                    <Select v-model="form.mode" :options="modeOptions" optionLabel="label" optionValue="value" class="w-full" />
                </div>

                <div v-if="form.mode === 'prefer_path' || form.mode === 'relay_failover'">
                    <label class="block text-sm font-medium mb-1">{{ form.mode === 'relay_failover' ? '主中继、备中继 IP（逗号分隔）' : '指定中转节点 IP (按顺序，逗号分隔)' }}</label>
                    <div class="flex gap-2">
                        <InputText v-model="viaText" class="flex-1 font-mono" placeholder="例如 172.30.2.2" />
                        <Select
                            :options="deviceIpOptions"
                            optionLabel="label"
                            optionValue="value"
                            placeholder="添加跳点"
                            class="w-44"
                            @update:modelValue="appendVia"
                        />
                    </div>
                    <p v-if="form.mode === 'relay_failover'" class="mt-1 text-sm text-gray-500">源、目的和两个中继须在同一网络，并运行支持自动主备的版本。每个候选只经过一个中继。</p>
                    <p v-else class="mt-1 text-sm text-gray-500">各跳需运行 Pro 版并接收此策略；相邻跳点需已建立连接。</p>
                </div>

                <div class="flex flex-wrap gap-6 pt-2">
                    <div class="flex items-center gap-2">
                        <ToggleSwitch v-model="form.fallback" inputId="polFallback" />
                        <label for="polFallback" class="text-sm">失败自动回退原链路</label>
                    </div>
                    <div class="flex items-center gap-2">
                        <ToggleSwitch v-model="form.protect_relay" inputId="polProtect" />
                        <label for="polProtect" class="text-sm">中继节点防蹭白名单</label>
                    </div>
                    <div class="flex items-center gap-2">
                        <ToggleSwitch v-model="form.enabled" inputId="polEnabled" />
                        <label for="polEnabled" class="text-sm">启用</label>
                    </div>
                </div>
            </div>
            <template #footer>
                <Button label="取消" text @click="dialogVisible = false" />
                <Button label="保存并下发" :loading="saving" @click="savePolicy" />
            </template>
        </Dialog>
    </div>
</template>
