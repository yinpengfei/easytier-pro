<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue';
import {
    Button, Column, DataTable, Dialog, Drawer, InputText, Tag, ToggleSwitch, useToast,
} from 'primevue';
import ApiClient, { ProMachineOverview } from '../modules/api';
import DeviceManagement from './DeviceManagement.vue';

const props = defineProps<{
    api?: ApiClient;
}>();

const toast = useToast();

const rows = ref<ProMachineOverview[]>([]);
const loading = ref(false);
const search = ref('');
const selectedTag = ref<string>('ALL');
const onlyWithIp = ref(false);

// Edit metadata dialog
const editDialogVisible = ref(false);
const editingDevice = ref<ProMachineOverview | null>(null);
const editAlias = ref('');
const editTagsText = ref('');
const savingMeta = ref(false);

// Join template dialog
const joinDialogVisible = ref(false);
const joinTarget = ref<ProMachineOverview | null>(null);
const joinIpv4 = ref('');
const joinAlias = ref('');
const joinTagsText = ref('');
const joinDisableRelay = ref(true);
const joining = ref(false);

// Manage device drawer
const manageDrawerVisible = ref(false);
const manageTarget = ref<ProMachineOverview | null>(null);

let timer: number | undefined;

const ipToNum = (ip: string): number => {
    if (!ip) return Number.MAX_SAFE_INTEGER;
    if (ip.includes(':')) {
        return Number.MAX_SAFE_INTEGER - 1;
    }
    const parts = ip.split('.');
    if (parts.length !== 4) return Number.MAX_SAFE_INTEGER;
    return parts.reduce((acc, p) => (acc << 8) + (parseInt(p, 10) || 0), 0) >>> 0;
};

const formatBytes = (bytes: number): string => {
    if (!bytes || bytes <= 0) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let v = bytes;
    let idx = 0;
    while (v >= 1024 && idx < units.length - 1) {
        v /= 1024;
        idx++;
    }
    return `${v.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
};

const formatLocation = (loc: any): string => {
    if (!loc) return '';
    if (typeof loc === 'string') return loc;
    const parts = [loc.country, loc.region, loc.city].filter(Boolean);
    return parts.join(' · ');
};

let isLoadingOverview = false;
const loadOverview = async () => {
    if (!props.api || isLoadingOverview) return;
    isLoadingOverview = true;
    try {
        const data = await props.api.get_pro_overview();
        rows.value = data.map((item) => ({
            ...item,
            _ipNum: ipToNum(item.virtual_ipv4),
            _realIpNum: ipToNum(item.real_ip),
        })) as any;
    } catch (e: any) {
        console.error('Failed to load pro overview', e);
    } finally {
        isLoadingOverview = false;
    }
};

onMounted(async () => {
    loading.value = true;
    await loadOverview();
    loading.value = false;
    timer = window.setInterval(loadOverview, 4000);
});

onUnmounted(() => {
    if (timer) window.clearInterval(timer);
});

const allTags = computed(() => {
    const set = new Set<string>();
    for (const r of rows.value) {
        for (const t of r.tags || []) {
            if (t.trim()) set.add(t.trim());
        }
    }
    return Array.from(set).sort();
});

const filteredRows = computed(() => {
    const q = search.value.trim().toLowerCase();
    return rows.value.filter((r) => {
        if (onlyWithIp.value && !r.virtual_ipv4) return false;
        if (selectedTag.value !== 'ALL' && !(r.tags || []).includes(selectedTag.value)) {
            return false;
        }
        if (!q) return true;
        const locStr = formatLocation(r.location).toLowerCase();
        return (
            (r.alias || '').toLowerCase().includes(q) ||
            (r.hostname || '').toLowerCase().includes(q) ||
            (r.virtual_ipv4 || '').toLowerCase().includes(q) ||
            (r.real_ip || '').toLowerCase().includes(q) ||
            locStr.includes(q) ||
            (r.tags || []).some((t) => t.toLowerCase().includes(q))
        );
    });
});

const openEditMeta = (row: ProMachineOverview) => {
    editingDevice.value = row;
    editAlias.value = row.alias || '';
    editTagsText.value = (row.tags || []).join(', ');
    editDialogVisible.value = true;
};

const saveMeta = async () => {
    if (!props.api || !editingDevice.value) return;
    savingMeta.value = true;
    try {
        const tags = editTagsText.value
            .split(/[,，]/)
            .map((s) => s.trim())
            .filter(Boolean);
        await props.api.update_pro_metadata(editingDevice.value.device_id, editAlias.value.trim(), tags);
        toast.add({ severity: 'success', summary: '已保存备注与标签', life: 2000 });
        editDialogVisible.value = false;
        await loadOverview();
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '保存失败', detail: String(e), life: 3000 });
    } finally {
        savingMeta.value = false;
    }
};

const openManage = (row: ProMachineOverview) => {
    manageTarget.value = row;
    manageDrawerVisible.value = true;
};

const openJoinDialog = (row: ProMachineOverview) => {
    joinTarget.value = row;
    joinIpv4.value = row.virtual_ipv4 || '';
    joinAlias.value = row.alias || row.hostname;
    joinTagsText.value = (row.tags || []).join(', ');
    joinDisableRelay.value = true;
    joinDialogVisible.value = true;
};

const submitJoin = async () => {
    if (!props.api || !joinTarget.value) return;
    if (!joinIpv4.value.trim()) {
        toast.add({ severity: 'warn', summary: '请填写虚拟 IP', life: 2500 });
        return;
    }
    joining.value = true;
    try {
        const tags = joinTagsText.value
            .split(/[,，]/)
            .map((s) => s.trim())
            .filter(Boolean);
        await props.api.join_pro_template(joinTarget.value.device_id, {
            virtual_ipv4: joinIpv4.value.trim(),
            alias: joinAlias.value.trim() || undefined,
            tags,
            disable_relay_data: joinDisableRelay.value,
        });
        toast.add({ severity: 'success', summary: '一键入网成功', detail: `已分配 ${joinIpv4.value}`, life: 2500 });
        joinDialogVisible.value = false;
        await loadOverview();
    } catch (e: any) {
        toast.add({ severity: 'error', summary: '入网失败', detail: String(e?.response?.data || e), life: 3500 });
    } finally {
        joining.value = false;
    }
};
</script>

<template>
    <div class="space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
            <div>
                <h2 class="text-2xl font-bold text-gray-800 dark:text-gray-100">设备总览 (Pro)</h2>
                <p class="text-sm text-gray-500">支持自然 IP 排序、公网真实 IP 显示、备注/标签分组与一键模板入网</p>
            </div>
            <div class="flex flex-wrap items-center gap-2">
                <InputText v-model="search" placeholder="搜索备注 / IP / 主机名 / 标签..." class="w-64" />
                <div class="flex items-center gap-2 px-2">
                    <ToggleSwitch v-model="onlyWithIp" inputId="onlyWithIp" />
                    <label for="onlyWithIp" class="text-sm text-gray-600 dark:text-gray-300">仅看已分配IP</label>
                </div>
                <Button icon="pi pi-refresh" severity="secondary" outlined @click="loadOverview" />
            </div>
        </div>

        <div v-if="allTags.length > 0" class="flex flex-wrap items-center gap-2">
            <Button
                label="全部"
                size="small"
                :severity="selectedTag === 'ALL' ? 'primary' : 'secondary'"
                :outlined="selectedTag !== 'ALL'"
                @click="selectedTag = 'ALL'"
            />
            <Button
                v-for="tag in allTags"
                :key="tag"
                :label="tag"
                size="small"
                :severity="selectedTag === tag ? 'primary' : 'secondary'"
                :outlined="selectedTag !== tag"
                @click="selectedTag = tag"
            />
        </div>

        <DataTable
            :value="filteredRows"
            :loading="loading"
            sortField="_ipNum"
            :sortOrder="1"
            stripedRows
            responsiveLayout="scroll"
            class="text-sm"
        >
            <Column field="alias" header="设备 / 备注" sortable style="min-width: 12rem">
                <template #body="{ data }">
                    <div class="flex items-center justify-between gap-2">
                        <div>
                            <div class="font-semibold text-gray-900 dark:text-white">
                                {{ data.alias || data.hostname }}
                            </div>
                            <div class="text-xs text-gray-500">
                                {{ data.hostname }} · {{ data.version }}
                            </div>
                        </div>
                        <Button icon="pi pi-pencil" text rounded size="small" @click="openEditMeta(data)" />
                    </div>
                </template>
            </Column>

            <Column field="_ipNum" header="虚拟 IP" sortable style="min-width: 9.5rem">
                <template #body="{ data }">
                    <div class="flex items-center gap-2">
                        <span v-if="data.virtual_ipv4" class="font-mono font-medium">
                            {{ data.virtual_ipv4 }}/{{ data.network_length }}
                        </span>
                        <span v-else class="text-gray-400">{{ data.running ? 'IP 待确认' : '未入网' }}</span>
                        <Tag
                            :value="data.running ? '运行中' : '停止'"
                            :severity="data.running ? 'success' : 'secondary'"
                        />
                        <Tag
                            v-if="data.running && data.stats_stale"
                            :value="data.stats_updated_at ? '状态已过期' : '状态采集中'"
                            severity="warn"
                            :title="data.stats_updated_at ? `最后更新：${data.stats_updated_at}` : '等待后台更新设备状态'"
                        />
                    </div>
                </template>
            </Column>

            <Column field="_realIpNum" header="公网真实 IP" sortable style="min-width: 10rem">
                <template #body="{ data }">
                    <div>
                        <div class="font-mono">{{ data.real_ip || '-' }}</div>
                        <div v-if="formatLocation(data.location)" class="text-xs text-gray-500">
                            {{ formatLocation(data.location) }}
                        </div>
                    </div>
                </template>
            </Column>

            <Column field="nat_type" header="NAT 类型" sortable style="min-width: 7rem">
                <template #body="{ data }">
                    <Tag :value="data.nat_type || 'Unknown'" severity="info" />
                </template>
            </Column>

            <Column header="标签 & 中继策略" style="min-width: 11rem">
                <template #body="{ data }">
                    <div class="flex flex-wrap gap-1">
                        <Tag v-for="t in data.tags" :key="t" :value="t" severity="secondary" />
                        <Tag v-if="data.disable_relay_data" value="禁中继" severity="warn" />
                        <Tag
                            v-if="data.relay_peer_whitelist && data.relay_peer_whitelist.length > 0"
                            :value="`白名单(${data.relay_peer_whitelist.length})`"
                            severity="contrast"
                        />
                    </div>
                </template>
            </Column>

            <Column header="流量 (RX / TX)" style="min-width: 9rem">
                <template #body="{ data }">
                    <div class="font-mono text-xs">
                        <div>↓ {{ data.stats_stale && !data.stats_updated_at ? '—' : formatBytes(data.rx_bytes) }}</div>
                        <div>↑ {{ data.stats_stale && !data.stats_updated_at ? '—' : formatBytes(data.tx_bytes) }}</div>
                    </div>
                </template>
            </Column>

            <Column field="peer_count" header="节点" sortable style="min-width: 4.5rem">
                <template #body="{ data }">
                    {{ data.stats_stale && !data.stats_updated_at ? '—' : data.peer_count }}
                </template>
            </Column>

            <Column header="操作" style="min-width: 9rem">
                <template #body="{ data }">
                    <div class="flex items-center gap-1">
                        <Button
                            v-if="!data.instance_id && !data.running"
                            label="入网"
                            icon="pi pi-plus"
                            size="small"
                            severity="success"
                            @click="openJoinDialog(data)"
                        />
                        <Button
                            label="管理"
                            icon="pi pi-cog"
                            size="small"
                            outlined
                            @click="openManage(data)"
                        />
                    </div>
                </template>
            </Column>
        </DataTable>

        <!-- Right Side Drawer for Device Management -->
        <Drawer
            v-model:visible="manageDrawerVisible"
            position="right"
            :header="`设备管理 - ${manageTarget?.alias || manageTarget?.hostname || ''}`"
            style="width: 780px; max-width: 95vw;"
        >
            <DeviceManagement
                v-if="manageDrawerVisible && manageTarget && props.api"
                :api="props.api"
                :prop-device-id="manageTarget.device_id"
                :prop-instance-id="manageTarget.instance_id || undefined"
                @update="loadOverview"
            />
        </Drawer>

        <!-- Edit metadata dialog -->
        <Dialog v-model:visible="editDialogVisible" header="编辑设备备注与标签" modal class="w-96">
            <div class="space-y-3">
                <div>
                    <label class="block text-sm font-medium mb-1">设备备注 (Alias)</label>
                    <InputText v-model="editAlias" class="w-full" placeholder="例如：广州腾讯云 tx-gz" />
                </div>
                <div>
                    <label class="block text-sm font-medium mb-1">标签 (逗号分隔)</label>
                    <InputText v-model="editTagsText" class="w-full" placeholder="例如：国内, 腾讯云, 出口" />
                </div>
            </div>
            <template #footer>
                <Button label="取消" text @click="editDialogVisible = false" />
                <Button label="保存" :loading="savingMeta" @click="saveMeta" />
            </template>
        </Dialog>

        <!-- Join template dialog -->
        <Dialog v-model:visible="joinDialogVisible" header="一键套用网络模板入网" modal class="w-96">
            <div class="space-y-3" v-if="joinTarget">
                <div class="text-sm text-gray-500">
                    目标设备：<span class="font-semibold text-gray-800 dark:text-gray-100">{{ joinTarget.hostname }}</span>
                </div>
                <div>
                    <label class="block text-sm font-medium mb-1">分配虚拟 IPv4 *</label>
                    <InputText v-model="joinIpv4" class="w-full font-mono" placeholder="例如：172.30.1.100" />
                </div>
                <div>
                    <label class="block text-sm font-medium mb-1">设备备注</label>
                    <InputText v-model="joinAlias" class="w-full" />
                </div>
                <div>
                    <label class="block text-sm font-medium mb-1">标签 (逗号分隔)</label>
                    <InputText v-model="joinTagsText" class="w-full" />
                </div>
                <div class="flex items-center gap-2 pt-1">
                    <ToggleSwitch v-model="joinDisableRelay" inputId="joinDisableRelay" />
                    <label for="joinDisableRelay" class="text-sm">禁止为其他节点中继业务流量</label>
                </div>
            </div>
            <template #footer>
                <Button label="取消" text @click="joinDialogVisible = false" />
                <Button label="立即下发并启动" :loading="joining" @click="submitJoin" />
            </template>
        </Dialog>
    </div>
</template>
