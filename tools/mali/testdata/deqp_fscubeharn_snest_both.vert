attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct subSubStructType
{
	mediump sampler2D mss0;
	mediump samplerCube mss1;
};
struct subStructType
{
	mediump samplerCube ms0;
	mediump sampler2D ms1[2];
	subSubStructType ms2[2];
};
struct structType
{
	mediump sampler2D m0;
	subStructType m1;
	mediump samplerCube m2;
};
uniform structType u_var;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec4(texture2D(u_var.m0, vec2(0.0)), vec4(0.69, 0.07, 0.62, 0.03));
	v_vtxOut *= compare_vec4(textureCube(u_var.m1.ms0, vec3(0.0)), vec4(0.70, 0.90, 0.16, 0.41));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms1[0], vec2(0.0)), vec4(0.98, 0.30, 0.69, 0.77));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms1[1], vec2(0.0)), vec4(0.51, 0.30, 0.42, 0.41));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms2[0].mss0, vec2(0.0)), vec4(0.05, 0.11, 0.98, 0.20));
	v_vtxOut *= compare_vec4(textureCube(u_var.m1.ms2[0].mss1, vec3(0.0)), vec4(0.38, 0.48, 0.09, 0.98));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms2[1].mss0, vec2(0.0)), vec4(0.11, 0.71, 0.73, 0.22));
	v_vtxOut *= compare_vec4(textureCube(u_var.m1.ms2[1].mss1, vec3(0.0)), vec4(0.26, 0.71, 0.72, 0.80));
	v_vtxOut *= compare_vec4(textureCube(u_var.m2, vec3(0.0)), vec4(0.80, 0.89, 0.48, 0.73));
}
