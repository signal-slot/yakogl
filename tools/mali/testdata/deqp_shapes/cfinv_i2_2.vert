attribute mediump vec4 a_input;
varying mediump vec4 v_unrelated;
invariant gl_Position;
void main ()
{
    mediump vec4 position = vec4(0.0, 0.0, 0.0, 0.0);
    mediump vec4 value1 = a_input;
    mediump vec4 value2 = a_input;
    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);
    for (mediump int i = 0; i < 13; ++i)
    {
        value1 *= 1.9;
        v_unrelated = v_unrelated*1.3 + a_input.xyzx * value1.xyxw;
    }
    for (mediump int i = 0; i < 13; ++i)
    {
        value2 *= 1.9;
        position = position*1.3 + a_input.xyzx * value2.xyxw;
    }
    gl_Position = a_input + 0.05 * vec4(fract(position.xyz / 1.0e2), 1.0);
}
