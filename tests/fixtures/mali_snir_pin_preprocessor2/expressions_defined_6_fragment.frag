precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;

#define X 0
#define Y 1
#undef Y
void main()
{
    #if defined(X) && (defined(Y) || (X == 0))
        out0 = 1.0;
    #else
        out0 = 0.0;
    #endif
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
