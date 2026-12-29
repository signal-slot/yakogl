attribute highp vec4 a_position;
attribute highp mat3 a_value;
varying highp vec4 v_color;
void main (void)
{
    gl_Position = a_position;

    highp vec3 normalizedValue = (a_value[1]) / float(10);
    highp vec3 positiveNormalizedValue = (normalizedValue + vec3(1.0)) / 2.0;
    v_color = vec4(positiveNormalizedValue.xyz, 1.0);
}
