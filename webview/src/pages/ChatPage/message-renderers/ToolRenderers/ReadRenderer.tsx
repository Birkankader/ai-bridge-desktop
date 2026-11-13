import {ToolUseBlockDto} from "@/types";
import {cn} from "@/utils/cn";
import {RendererProps, ToolHeader, ToolWrapper} from "./common";
import { OpenFileName } from '@/pages/ChatPage/message-renderers/ToolRenderers/common/OpenFileName';

class ReadToolUseDto extends ToolUseBlockDto {
    caller: { type: 'direct' };
    declare input: {
        file_path: string;
    };
}

export function ReadRenderer(props: RendererProps) {
    const toolUse = props.toolUse as unknown as ReadToolUseDto;
    // const toolResult = props.toolResult as BashToolResultDto | undefined;

    const name = toolUse.name;
    const path = toolUse.input?.file_path ?? '';
    const fileName = path.split('/').reverse()[0];
    // const output = toolResult?.message?.content[0].content ?? '' as string;

    return (
        <ToolWrapper message={props.message} groupClassName="pb-2.5">
            <ToolHeader name={name}>
                <OpenFileName path={path}
                    className={cn("text-text-primary/80 text-label font-mono")}
                >{fileName}</OpenFileName>
            </ToolHeader>
        </ToolWrapper>
    )
}
