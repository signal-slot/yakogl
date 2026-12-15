precision mediump float;
uniform float ua;
uniform float ub;
uniform float uc;
uniform float ud;
float sq(float x) { return x * x; }
void main()
{
    gl_FragColor = vec4(sq(ua * ub * uc * ud), 0.0, 0.0, 1.0);
}
