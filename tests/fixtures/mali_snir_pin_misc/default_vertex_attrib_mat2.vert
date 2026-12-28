attribute highp vec4 a_position;
attribute highp mat2 a_value;
varying highp vec4 v_color;
void main (void)
{
    gl_Position = a_position;

    highp vec2 normalizedValue = (a_value[1]) / float(10);
    highp vec2 positiveNormalizedValue = (normalizedValue + vec2(1.0)) / 2.0;
    v_color = vec4(positiveNormalizedValue.xy, 0.0, 1.0);
}
