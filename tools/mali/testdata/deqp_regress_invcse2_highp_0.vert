attribute highp vec4 a_input;
varying mediump vec4 v_unrelated;
invariant gl_Position;
void main ()
{
    highp vec4 a = 1.0e14 * (a_input.xxxx + a_input.yyyy);
    highp vec4 b = (1.0e14 * (a_input.xxxx + a_input.yyyy)) * (1.0e14 * (a_input.xxxx + a_input.yyyy)) / 1.0e14 / 1.0e14;
    highp vec4 c = a * a;
    highp vec4 d = c / 1.0e14 / 1.0e14;
    v_unrelated = a + b + c + d;
    gl_Position = a_input + d;
}
