import {useSettings} from '@/contexts/SettingsContext';
import {useClaudeSettings} from '@/contexts/ClaudeSettingsContext';
import {useWorkingDir} from '@/contexts/WorkingDirContext';
import {useTranslation} from '@/i18n';
import {Tabs} from '@/components/Tabs';

export function ScopeTabs() {
    const {scope, setScope} = useSettings();
    const {setScope: setClaudeScope} = useClaudeSettings();
    const {workingDirectory} = useWorkingDir();
    const {t} = useTranslation('settings');

    const handleScopeChange = (newScope: 'global' | 'project') => {
        setScope(newScope);
        setClaudeScope(newScope);
    };

    // A switch (board 2B's "seg"): the scope is a choice between two views of the
    // same page, not two pages, so it reads as one control.
    return (
        <div className="workbench-settings-scope workbench-settings-column">
            <Tabs
                look="segmented"
                label={t('scope.label')}
                value={scope}
                onSelect={handleScopeChange}
                items={[
                    {id: 'global', label: t('scope.global')},
                    {
                        id: 'project',
                        label: t('scope.project'),
                        disabled: !workingDirectory,
                        title: !workingDirectory ? t('scope.projectDisabledTooltip') : undefined,
                    },
                ]}
            />
        </div>
    );
}
