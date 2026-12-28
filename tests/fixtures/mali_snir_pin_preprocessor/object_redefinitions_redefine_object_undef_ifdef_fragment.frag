precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;

#define ADEFINE 1
#define ADEFINE 1
#undef ADEFINE

#ifdef ADEFINE
#define VALUE 0.0
#else
#define VALUE 1.0
#endif

void main()
{
    out0 = VALUE;
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
