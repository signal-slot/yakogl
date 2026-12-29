precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;

void main()
{
#if 1
#    if 0
    out0 = -1.0;
#    else
#        if 0
    out0 = -1.0;
#        elif 1
    out0 = 1.0;
#        else
    out0 = -1.0;
#        endif
#    endif
#endif
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
