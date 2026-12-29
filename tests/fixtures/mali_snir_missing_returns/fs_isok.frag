precision mediump float;
varying mediump float v_in;
uniform float u_ref;
bool isOk(float a, float b) { return abs(a - b) <= 0.05; }
float f(float x)
{
    if (x > 0.5)
        return x;
    else if (x > 0.0)
        return -x;
}
void main()
{
    bool r = isOk(f(v_in), u_ref);
    gl_FragColor = vec4(r, r, r, 1.0);
}
