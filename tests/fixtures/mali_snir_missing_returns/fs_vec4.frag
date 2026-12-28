precision mediump float;
varying mediump float v_in;
uniform float u_ref;
vec4 f(float x)
{
    if (x > 0.0)
        return vec4(-x, x, 0.0, 1.0);
}
void main()
{
    gl_FragColor = f(v_in);
}
