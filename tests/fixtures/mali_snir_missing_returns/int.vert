attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump vec4 v_c;
int f(int i)
{
    if (i > 0)
        return i * 2;
}
void main()
{
    v_c = vec4(float(f(int(a_in))), a_in, a_in, 1.0);
    gl_Position = a_pos;
}
