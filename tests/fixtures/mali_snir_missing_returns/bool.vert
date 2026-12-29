attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump vec4 v_c;
bool f(float x)
{
    if (x > 0.0)
        return true;
}
void main()
{
    v_c = vec4(f(a_in) ? 1.0 : 0.0, a_in, 0.0, 1.0);
    gl_Position = a_pos;
}
