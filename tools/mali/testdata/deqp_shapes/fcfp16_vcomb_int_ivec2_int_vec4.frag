precision mediump float;
precision mediump int;

bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); }
varying float v_in0;
varying vec2 v_in1;
varying float v_in2;
uniform vec4 ref_out0;
vec4 out0;


void main()
{
    int in0 = int(v_in0 * 1.0025);
ivec2 in1 = ivec2(v_in1 * 1.0025);
int in2 = int(v_in2 * 1.0025);

    out0 = vec4(in0, in1, in2);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
