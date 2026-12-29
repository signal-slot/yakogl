attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump vec4 v_c;
float f(float x)
{
    if (x > 0.0)
        return -x;
}
void main()
{
    v_c = vec4(f(a_in), f(a_pos.y), 0.0, 1.0);
    gl_Position = a_pos;
}
