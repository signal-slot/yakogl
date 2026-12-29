attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump vec4 v_c;
float f(float x)
{
    for (int i = 0; i < 3; i++)
    {
        if (x > float(i))
            return x - float(i);
    }
}
void main()
{
    v_c = vec4(f(a_in), a_in, 0.0, 1.0);
    gl_Position = a_pos;
}
