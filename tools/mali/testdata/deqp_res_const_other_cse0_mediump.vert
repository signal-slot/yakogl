attribute mediump vec4 a_input;
varying mediump vec4 v_unrelated;
invariant gl_Position;
void main ()
{
    v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);
    gl_Position = a_input + (1.0e4*a_input.x*a_input.xxxx + 1.0e4*a_input.y*a_input.yyyy) * 1.0e-4;
}
