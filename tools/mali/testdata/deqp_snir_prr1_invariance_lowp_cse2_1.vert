attribute lowp vec4 a_input;
varying mediump vec4 v_unrelated;
invariant gl_Position;
void main ()
{
    lowp vec4 a = 1.1 * (a_input.xxxx + a_input.yyyy);
    lowp vec4 c = a * a;
    lowp vec4 d = c / 1.1 / 1.1;
    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);
    gl_Position = a_input + d;
}
