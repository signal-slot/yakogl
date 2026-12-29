precision mediump float;
precision mediump int;

bool isOk (mat2 a, mat2 b, float eps) { vec2 diff = max(abs(a[0]-b[0]), abs(a[1]-b[1])); return all(lessThanEqual(diff, vec2(eps))); }
varying float in0;
varying float in1;
varying float in2;
varying float in3;
uniform mat2 ref_out0;
mat2 out0;


void main()
{
    
    out0 = mat2(in0, in1, in2, in3);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
