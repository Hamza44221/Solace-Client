type SettingSliderProps = {
  id: string;
  'aria-describedby'?: string;
  min: number;
  max: number;
  step: number;
  value: number;
  valueLabel: string;
  onChange: (value: number) => void;
};

export function SettingSlider({ value, valueLabel, onChange, ...inputProps }: SettingSliderProps) {
  return (
    <div className="flex w-52 items-center gap-3">
      <input
        {...inputProps}
        type="range"
        value={value}
        aria-valuetext={valueLabel}
        onChange={(event) => onChange(event.currentTarget.valueAsNumber)}
        className="interactive-transition h-6 min-w-0 flex-1 cursor-pointer appearance-none rounded-full bg-transparent accent-accent-emerald
          [&::-webkit-slider-runnable-track]:interactive-transition [&::-moz-range-track]:interactive-transition
          [&::-webkit-slider-runnable-track]:h-1.5 [&::-webkit-slider-runnable-track]:rounded-full [&::-webkit-slider-runnable-track]:bg-ink/10 hover:[&::-webkit-slider-runnable-track]:bg-ink/20
          [&::-webkit-slider-thumb]:-mt-[5px] [&::-webkit-slider-thumb]:size-4 [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:bg-white [&::-webkit-slider-thumb]:shadow-card
          [&::-moz-range-track]:h-1.5 [&::-moz-range-track]:rounded-full [&::-moz-range-track]:bg-ink/10 hover:[&::-moz-range-track]:bg-ink/20
          [&::-moz-range-thumb]:size-4 [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-0 [&::-moz-range-thumb]:bg-white [&::-moz-range-thumb]:shadow-card"
      />
      <output htmlFor={inputProps.id} aria-hidden="true" className="w-12 text-right text-sm font-semibold tabular-nums text-primary">
        {valueLabel}
      </output>
    </div>
  );
}
