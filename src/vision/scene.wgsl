// The draw and shadow passes share all transforms, including wheel animation.
struct Globals {
    projection: mat4x4f,
    body: mat4x4f,
    alignment: mat4x4f,
    light: mat4x4f,
    eye: vec4f,       // w = car length, or zero when there is no valid pose
    right: vec4f,
    up: vec4f,
    forward: vec4f,
    sun: vec4f,
    wheels: vec4f,    // distance, steering, half of wheelbase / track adjustments
    options: vec4f,   // show kit, guide line, lane width, lift
    sensor: vec4f,    // colour mode, threshold, exposure, radial distortion
    optics: vec4f,    // noise, timestamp, aspect ratio
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
@group(2) @binding(0) var depths: texture_depth_2d;
@group(2) @binding(1) var depth_sampler: sampler_comparison;

struct Pixel {
    @builtin(position) pos: vec4f,
    @location(0) xy: vec2f,
};

@vertex fn vs_screen(@builtin(vertex_index) i: u32) -> Pixel {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return Pixel(vec4f(p, 0.99, 1.0), p);
}

fn hash(p: vec2f) -> f32 {
    var a = fract(p.xyx * vec3f(0.1031, 0.1087, 0.0973));
    a += dot(a, a.yzx + vec3f(33.33));
    return fract((a.x + a.y) * a.z);
}

fn noise(p: vec2f) -> f32 {
    let u = fract(p);
    let f = u*u*(3.0-2.0*u);
    let q = floor(p);
    return mix(mix(hash(q), hash(q+vec2f(1,0)), f.x),
               mix(hash(q+vec2f(0,1)), hash(q+vec2f(1,1)), f.x), f.y);
}

const horizon = vec3f(0.854, 0.919, 0.966);
@fragment fn fs_sky(i: Pixel) -> @location(0) vec4f {
    let ray = normalize(g.forward.xyz + i.xy.x*g.right.xyz + i.xy.y*g.up.xyz);
    let h = max(ray.z,0.0);
    let base = mix(horizon, vec3f(0.252,0.565,0.846), 1.0-exp(-4.4*h));
    let p = 2.15*ray.xy/(0.125+h);
    let formation = 0.55*noise(p) + 0.26*noise(2.14*p) + 0.13*noise(4.41*p) + 0.06*noise(8.9*p);
    let clouds = smoothstep(0.53,0.76,formation) * smoothstep(0.01,0.23,h);
    let gleam = pow(max(dot(ray,g.sun.xyz),0.0),32.0);
    var color = mix(base,vec3f(1.0,0.99,0.95),clouds*0.84) + gleam*vec3f(0.4,0.33,0.23);
    let ridge = 0.034 + 0.092*noise(6.0*ray.xy) + 0.037*noise(15.0*ray.xy);
    color = mix(color, vec3f(0.68,0.79,0.84), 1.0-smoothstep(ridge-0.003,ridge,ray.z));
    return vec4f(color,1.0);
}

struct Vertex {
    @location(0) p: vec3f,
    @location(1) n: vec3f,
    @location(2) color: vec4f,
    @location(3) uv: vec2f,
    @location(4) material: vec4f,
    @location(5) axle: vec4f,
};
struct Surface {
    @builtin(position) clip: vec4f,
    @location(0) point: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) material: vec4f,
};

fn roll_wheel(p: vec3f, spin: f32, steer: f32) -> vec3f {
    let x = p.x*cos(spin)+p.z*sin(spin);
    let z = p.z*cos(spin)-p.x*sin(spin);
    return vec3f(cos(steer)*x-sin(steer)*p.y, sin(steer)*x+cos(steer)*p.y, z);
}

fn transform(v: Vertex, matrix: mat4x4f) -> Surface {
    var pos = v.p;
    var normal = v.n;
    if (v.material.z >= 20.0) {
        pos = (g.alignment * vec4f(pos,1.0)).xyz;
        normal = (g.alignment * vec4f(normal,0.0)).xyz;
        if (v.axle.w != 0.0) {
            let pivot = (g.alignment * vec4f(v.axle.xyz,1.0)).xyz;
            let spin = g.wheels.x / max(0.004, pivot.z-g.options.w);
            let steer = select(0.0, g.wheels.y, v.axle.w > 0.0);
            let delta = vec3f(v.axle.w*g.wheels.z, sign(pivot.y)*g.wheels.w, 0.0);
            pos = pivot + delta + roll_wheel(pos-pivot,spin,steer);
            normal = roll_wheel(normal,spin,steer);
        }
        pos = (g.body * vec4f(pos,1.0)).xyz;
        normal = (g.body * vec4f(normal,0.0)).xyz;
    }
    var clip = matrix*vec4f(pos,1.0);
    if (v.material.z > 20.5 && g.options.x < 0.5) {
        clip = vec4f(0,0,-1,1);
    }
    return Surface(clip,pos,normal,v.uv,v.color,v.material);
}

@vertex fn vs_world(v: Vertex) -> Surface { return transform(v,g.projection); }
@vertex fn vs_light(v: Vertex) -> Surface { return transform(v,g.light); }

@fragment fn fs_light(v: Surface) {
    if (textureSample(image,image_sampler,v.uv).a*v.color.a < 0.48) { discard; }
}

fn shadow_at(p: vec3f, n: vec3f) -> f32 {
    let q = (g.light * vec4f(p+n*0.001,1.0)).xyz;
    let uv = q.xy*vec2f(0.5,-0.5) + 0.5;
    let fade = smoothstep(0.74,0.99,max(abs(q.x),abs(q.y)));
    if (fade >= 1.0 || q.z < 0.0 || q.z >= 1.0) { return 1.0; }
    var lit = 0.0;
    for (var y=-1; y<=1; y++) {
        for (var x=-1; x<=1; x++) {
            lit += textureSampleCompareLevel(depths,depth_sampler,uv+vec2f(f32(x),f32(y))/2048.0,q.z-0.000045);
        }
    }
    return mix(lit/9.0,1.0,fade);
}

// All lane paint is generated in metric track space, independent of viewport scale.
fn band(x: f32, center: f32, half_width: f32, aa: f32) -> f32 {
    return 1.0-smoothstep(half_width-aa,half_width+aa,abs(x-center));
}
fn pavement(v: Surface, base: vec3f, dx: vec2f, pixel: f32) -> vec3f {
    let kind = i32(round(v.material.z));
    let u = v.uv.x;
    let side = abs(u);
    let s = v.uv.y;
    let half = g.options.z*0.5;
    let p = v.point.xy;
    let edge = clamp(dx.x*0.55,0.0001,0.16);
    let line = clamp(dx.y*0.55,0.001,0.14);
    let white = vec3f(0.91,0.935,0.96);
    let yellow = vec3f(1.0,0.60,0.018);
    let red = vec3f(0.84,0.055,0.026);
    var paint = base;
    let spots = (hash(floor(410.0*p))-0.5)*0.45*(1.0-smoothstep(0.0015,0.010,pixel));
    let weather = 0.11*noise(12.0*p) + 0.07*noise(4.0*p) + 0.04*noise(0.8*p);
    if (kind == 1 || kind == 5) {
        let mow = select(0.93,1.05,fract(p.y/6.0) > 0.5);
        paint *= mow * (0.83 + spots + 0.26*noise(115.0*p) + weather);
        if (kind == 1) {return paint;}
    }
    if (kind >= 9 && kind <= 10) {
        let check = floor((u+1.0)*half/0.105)+floor(s/0.105);
        let color = select(white,vec3f(0.018),fract(check*0.5)>0.2);
        paint = mix(paint, color, band(s,0.21,0.21,line));
    }
    if (kind == 3 || kind == 6 || kind == 7 || kind == 8) {
        let arrow = fract((s+side*0.315)*0.95);
        let ink = select(yellow,white,kind==6 || kind==7);
        let mask = band(arrow,0.55,0.054,line)*band(u,0.0,0.41,edge);
        paint = mix(paint, ink, mask*(1.0-smoothstep(0.18,0.65,dx.y)));
    }
    if (kind == 4) {
        let ripple = band(fract(s/0.40),0.5,0.08,line);
        paint = mix(paint, yellow,ripple*smoothstep(0.54,0.61,side));
    }
    if (kind == 7) {
        let stripes = band(fract(s*1.8),0.5,0.35,line);
        paint = mix(paint,white,band(side,0.56,0.065,edge)*stripes);
    }
    if (g.options.y > 0.5 && kind == 2) {
        paint = mix(paint, yellow, band(u,0.0,0.015/half,edge)*band(fract(s),0.5,0.26,line));
    }
    // Continuous white edge lines and two-colour safety kerbs.
    let border = band(side,0.824,0.026,edge);
    let accent = select(red,yellow,kind==3 || kind==4 || kind==8);
    let tile = mix(white,accent,band(fract(s/0.84),0.5,0.25,line));
    paint = mix(paint,white,border);
    paint = mix(paint,tile,smoothstep(0.895-edge,0.895+edge,side));
    let detail = (noise(185.0*p)-0.5)*(1.0-smoothstep(0.004,0.03,pixel));
    return paint*(0.88 + weather + 0.30*detail + spots);
}

@fragment fn fs_world(v: Surface) -> @location(0) vec4f {
    let texel = textureSample(image,image_sampler,v.uv)*v.color;
    let uv_width = fwidth(v.uv);
    let pixel = length(fwidth(v.point.xy));
    if (texel.a < 0.48) {discard;}
    let light = g.sun.xyz;
    let dist = distance(g.eye.xyz, v.point);
    let camera = normalize(g.eye.xyz-v.point);
    var n = normalize(v.normal + vec3f(0,0,0.000001));
    if (dot(camera,n)<0.0) {n = -n;}
    let nl = max(0.0,dot(n,light));
    let reflected = normalize(camera+light);
    let gloss = 1.0-clamp(v.material.x,0.08,1.0);
    let metal = v.material.y;
    let kind = v.material.z;
    let shade = shadow_at(v.point,n);
    var albedo = texel.rgb;
    if (kind > 0.5 && kind < 11.0) { albedo = pavement(v,albedo,uv_width,pixel); }
    var ambient = mix(vec3f(0.24,0.19,0.17),vec3f(0.39,0.467,0.585),0.5+0.5*n.z);
    let diffuse = vec3f(1.05,0.994,0.91)*nl*shade;
    let shine = pow(max(0.0,dot(n,reflected)), exp2(3.0+7.5*gloss));
    let fresnel = pow(1.0-clamp(dot(camera,n),0.0,1.0),4.0);
    let metal_sky = smoothstep(-0.15,0.8,reflect(-camera,n).z);
    let spec = mix(vec3f(0.055),albedo,metal)*(0.06+gloss*gloss*2.5)*shine*shade;
    let sheen = mix(vec3f(0.12),vec3f(0.39,0.54,0.75),metal_sky);
    var rgb = albedo*(ambient+diffuse*(1.0-0.32*metal)) + spec;
    rgb += sheen*(gloss*gloss*fresnel*0.48+albedo*metal*0.52);
    rgb += v.material.w*albedo;
    if (kind < 11.0 && g.eye.w > 0.0) {
        let d = (v.point-g.body[3].xyz)/g.eye.w;
        let local = vec3f(dot(d,g.body[0].xyz),dot(d,g.body[1].xyz),dot(d,g.body[2].xyz));
        let outer = length(local*vec3f(1.8,3.3,5.0));
        rgb *= 0.42+0.58*smoothstep(0.15,1.23,outer);
    }
    let fog = 1.0-exp(-0.005*max(0.0,dist-3.0)/(1.0+0.055*max(g.eye.z,0.0)));
    let gamma = pow(max(rgb,vec3f(0)),vec3f(1.0/2.2));
    return vec4f(mix(gamma,horizon,fog),1.0);
}
