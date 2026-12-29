attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump vec4 v_c;
float func(float f)
{
    if (f > 0.0)
        return -f;
    f = f * 2.0;
}
void main()
{
    v_c = vec4(func(a_in), a_in, 0.0, 1.0);
    gl_Position = a_pos;
}
