precision mediump float;
precision mediump int;

bool isOk (vec4 a, vec4 b, float eps) { return all(lessThanEqual(abs(a-b), (eps*abs(b) + eps))); }
varying vec2 v_in0;
varying vec2 v_in1;
uniform vec4 ref_out0;
vec4 out0;


void main()
{
    bvec2 in0 = bvec2(v_in0);
bvec2 in1 = bvec2(v_in1);

    out0 = vec4(in0, in1);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
