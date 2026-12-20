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
	v_vtxOut *= compare_vec4(texture2D(u_var.m0, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(textureCube(u_var.m1.ms0, vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms1[0], vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms1[1], vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms2[0].mss0, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(textureCube(u_var.m1.ms2[0].mss1, vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(texture2D(u_var.m1.ms2[1].mss0, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(textureCube(u_var.m1.ms2[1].mss1, vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(textureCube(u_var.m2, vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
}
