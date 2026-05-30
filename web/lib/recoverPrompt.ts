import type { SampleFile } from "./types";

/** User-visible line; structured metadata helps the agent call recover_selected. */
export function buildRecoverRequestMessage(
  file: SampleFile,
  layer: number,
): string {
  return [
    `请帮我恢复文件 ${file.file_name}`,
    `[系统信息] path=${file.path} mft_index=${file.mft_index} size=${file.size} layer=${layer} recoverable=${file.recoverable}`,
    `请直接调用 recover_selected，mft_ids 为 [${file.mft_index}]；恢复完成后告知保存目录。`,
  ].join("\n");
}
