precision highp float;
bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); }
uniform vec4 ref_out0;
vec4 out0;


void main()
{
    out0 = vec4(1.0, 2.0, 3.0, 4.0);
    out0.xy *= mat2(1.0, 0.0, 0.0, 1.0);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
